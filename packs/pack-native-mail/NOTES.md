# NOTES of `nativemail` (crate `pack-native-mail`), mend run after the second reading

- Lines of Rust: 808 code (`lib` 76, `declaration` 85, `forms` 150, `body` 230, `wire` 221, `report` 46), 698 tests;
  for 4,666 old lines of the brief's row (of which about 1,500 are ported here, the rest go to `mail`, `identity`,
  Check-in, or are tests). This run: 178 lines of code added and 99 taken out; 398 and 216 with the tests and notes.
- `cargo check -p pack-native-mail` after a one-line edit: 0.25 s; its tests: 1.42 s (`tools/crate_seconds.sh`, the
  median of three runs, on the builders' machine under load); 23 tests, one binary under `tests/`.
- It names `core-pack-api` alone of the core (its tests also `core-gate`, `core-grant`, `core-memory`, `core-setting` for
  the list of changes, and `proofs-host`), plus `serde_json` (the old driver's JSON crate) and `url` (the library
  under the old driver's `reqwest::Url`; 2.5.9, already in the workspace's lock, so its first build here cost nothing new).

## What it is
It fills ONE port, `identity.provider` (offered by `identity`, not landed on `rebuild`: its forms are spelt again in
`src/forms.rs` from its names page, with the `reference` the lead ordered into its spine run, and compared byte for
byte in a test). It keeps no row, has no verb a person calls, no kind, no job. Its wire's door is the port it offers,
`nativemail.server_api` (read outside; make: effect outside, NO look-up), which the base host fills: no pack calls it.

## Where each route's shapes were read from
| route | request read from | answer read from |
|---|---|---|
| `GET /.well-known/jmap` | old `stalwart.rs` `connect` (the session address) | old `connect` (capabilities, `apiUrl`, `downloadUrl`); the stand-in adds the other session properties of RFC 8620, 2 |
| `x:Domain/query` | NEW: the old driver was handed the domain's id; the filter on `name` follows the old `x:Account/query` | the `/query` envelope of RFC 8620, 5.5 |
| `x:Domain/get` | old `check_domain` (method, properties) | old `check_domain` (what it read); envelope RFC 8620, 5.1 |
| `x:Account/query`, `x:Account/get` | old `mailbox` and `provision_mailbox` | old `mailbox`; envelopes RFC 8620, 5.5 and 5.1 |
| `x:Account/set` `create` | old `provision_mailbox`, byte for byte | old `provision_mailbox` read `created/mailbox/id`; no body reads it here (below); `notCreated`: RFC 8620, 5.3 |
| close | none: the old driver sent no close and no account property that closes and keeps the mail is shown | `release` sends nothing |
The server's own source is not on the builders' machine: no shape here is read from it. Where the second reader cited
it (a unique index on name and domain; `/jmap` and `/jmap/` routed alike), this pack does not lean on it.

## The gate (the brief, section 6)
| # | result | tests |
|---|---|---|
| 1 | NOT PASSED: G19 (the host is a Setting's value; the Gate refuses the first read, nothing leaves); G27 (every request, the reads included, is a POST to one path, so no row can class the gets and queries as reads and the make as a write: G27 stops the READS of this wire, not only the make); NMAIL-PATH-SLASH; `identity` not on `rebuild` | refusal only: `the_gate_refuses_the_first_read_to_the_host_a_setting_names_and_nothing_leaves`; as values: `the_provision_reads_session_domain_and_account_then_journals_one_make`, `the_make_frame_is_the_old_drivers_body_and_names_the_login_only_by_its_handle` |
| 2 | NOT PASSED: G19, G27; `identity` not on `rebuild` (the reopen and tick that ask `prove`). The make declares no look-up (NMAIL-LOOKUP-BODY stays filed for the Gate's own look-up; `prove` does not need it) | as values: `a_provision_asked_again_finds_the_derived_account_and_journals_no_make`, `the_make_declares_no_look_up_and_no_answer_is_read_as_one` |
| 3 | NOT PASSED: G182, G181, G33 (`delivery-policy` is on `rebuild`: it answers Continue on every send, and a mail send is ambient, never held); NMAIL-VALUE-AT-ROWS (the rows are not brought) | values only: `the_pace_rows_are_values_in_the_row_form_of_delivery_pace` |
| 4 | NOT PASSED: no close that keeps the mailbox is known (the old driver had none), so `release` sends nothing and answers `identity.not_offered`; `signals` has no road a report comes in by; `identity.signal` is not on `rebuild` | `release_sends_nothing_and_answers_not_offered`, `no_request_this_wire_builds_destroys_or_updates`; the report rules as values: `a_report_of_the_server_meets_the_old_rules_before_it_is_told` |
| 5 | PART. PASSED: with the key empty no address and `describe` says so; an agent is refused the key, also one holding `setting.set` (the risky mark, with no Check-in override); the Owner's change, read from its row of `setting.change` (this key, this host, under no Grant), is in the list of changes once. NOT PASSED: "requests go to that host only" (G19) | `sentence_5_with_the_server_empty_the_pack_offers_no_address_and_describe_says_so`, `sentence_5_an_agent_holding_setting_set_is_refused_the_risky_key`, `sentence_5_an_agent_is_refused_the_key_and_the_owners_change_is_in_the_list_of_changes` |
| 6 | NOT PASSED: the erase and the second reader need a real provision (G19) and the address row and reads of `identity` (not on `rebuild`). What holds: the pack declares no kind and stores no row; a member without the powers is refused the entry and the port | `the_pack_declares_no_kind_and_stores_no_row_of_its_own`, `a_member_without_the_powers_is_refused_the_entry_and_the_port` |
| 7 | NOT PASSED: G19, G27 (where the broker places the key, and the scan of every row, receipt and replayed answer after a provision, need a request to leave). As values: a frame names the login by its handle and carries no authorization header; no request built destroys or updates | `the_make_frame_is_the_old_drivers_body_and_names_the_login_only_by_its_handle`, `no_request_this_wire_builds_destroys_or_updates` |

The four every pack owes: installed with the core's verb and used (every gate test); close, reopen and tick: the
Setting stands (`the_owners_server_setting_stands_after_reopen_and_ticks`; no effect is recovered, G19); a second reader
and an erase: NOT PASSED (sentence 6).

## The binding of a mailbox (HIGH 2 of the second reading)
- `provision` takes a standing account ONLY when its name is the one this pack derives for the identity:
  `mail-` and 32 hex digits, the first 16 bytes of the identity's hash (old `address_for_identity`,
  `mailbox_local_part`: 32 hex digits). Any other standing account of the name is `address_taken`, never adopted.
- The answer `Held` carries the reference `MailboxReference { server, account }` (old receipt
  `stalwart:<instance>:<account>`). `prove` with a reference: another server is refused with
  `nativemail.other_mailbox` before anything is sent; another account of the name after the read-back. With none (a
  make whose outcome was unknown): the derived mailbox is held; any other name cannot tell.
- The reference is at the END of `Provisioned::Held`, `ProveRequest` and `ReleaseRequest` (`NAMES-GAP[channel-identity]`,
  ordered into `identity`'s spine run by the lead).

## Could a make leave twice? (MED 15)
Two acts for one derived address that both read "absent" each journal a make. The far side can find the account again
by its derived name; a JMAP creation id lives within one request (RFC 8620, 5.3), so no id made from the act can bind
the make at the server. The make's answer (`created` or `notCreated`) goes to the Gate and is read by no body, so
"exists already" is never a failure here: `provision` answered `unknown`, and `prove` reads the one derived account
back. Whether the server refuses a second account of one name is the server's (not read here); `identity` refuses a
second request for a held address (`identity.address_taken`). For a named (not derived) address after a lost make,
`prove` with no reference cannot tell (never "not held"), and `identity` keeps its row as it stands.

## The old rules of `signals` (MED 19), line by line
- Kept as values (`report.rs`): an observation reference of 1 to 256 bytes; some traffic (deliveries or bounces); no
  more complaints than deliveries; no more replies and out-of-office answers than deliveries; the address is the
  identity's own mailbox (another identity's derived name refused); one observation keyed by the identity and its
  reference (`observation_key`).
- Not kept here, with why: a report older than the evidence held, and a reference reused with other counts, compare
  with stored rows: the `identity.signal` rows are `identity`'s (one signal of a sort per row), and this pack keeps no
  row. The evidence row named by the report: no road brings a report, so there is none. The warm-up policy and the
  Postmaster attestation: the standing is `identity.standing.warmup` of `identity`.
- `signals` still answers `identity.not_offered`: no request of the server's interface reads a report.

## Old lines (details in `PORTED.md`)
| piece | old lines | new |
|---|---|---|
| the server's interface (`stalwart.rs`) | 532 | `wire.rs`, `body.rs` |
| the provisioning of `native_mail.rs` | about 90 of 702 | `body.rs`, `wire::mailbox_parts`, `wire::derived_local_part` |
| address rules (`shared_validate.rs`) | about 75 | `wire::mailbox_parts` |
| the declaration (`native_mail/pack.rs`, `mailbox.rs`) | 346 | `declaration.rs`, `lib.rs` |
| the four caps (`identity_reputation.rs` 36-39) | 4 | `declaration::PACE_BY_STANDING` |
| the report's rules (`stalwart/reputation.rs` 66-77, 170-184, 225-245) | about 60 of 280 | `report.rs` |

## The provision intent's rules (MED 17)
Old `shared_validate.rs` 84-118 (called by old `native_mail.rs` 300-304) required an identity bound to an agent, whose
address is its own row's, of the platform email and a dedicated shape. The lead's ruling: no new field; the old rule
stands at the OFFERER: `identity` refuses a binding that is not an agent's and an address that is not its own row's
before it calls `provision` (ordered into its spine run). This pack keeps its own checks of the platform `email` and
the shape `own_address`; the place is marked `NAMES-GAP[channel-identity]` in `body::provision`.

## What stays after an erase
Nothing: the pack keeps no row. What the make leaves in the Gate's journal is the Gate's.

## NOT done
- The make's JMAP answer is read by no body (the Gate reads a status): NMAIL-EFFECT-ANSWER.
- The setup skill of the declaration's files (LOW 30 of the reading).
- The pace rows and the "always ask" mode row are not brought (NMAIL-VALUE-AT-ROWS).

## Names others lean on
None lean on it. The filler is named `nativemail`; its entries and forms are those of `identity.provider` plus the
`reference` above. The server's login handle: `server_login(host)` =
`Id::of(Purpose::new("nativemail.server_login"), &[host trimmed, ASCII lower case])`.

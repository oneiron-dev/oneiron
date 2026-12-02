# NOTES of `nativemail` (crate `pack-native-mail`), first build

- Lines of Rust: 729 code (`lib` 76, `declaration` 84, `forms` 137, `body` 207, `wire` 225), 605 tests; for 4,666 old
  lines of the brief's row (of which about 1,500 are ported here, the rest go to `mail`, `identity`, Check-in, or are tests).
- `cargo check -p pack-native-mail` after a one-line edit: 0.32 s (three runs of `tools/crate_seconds.sh`: 0.28 to 0.38 s, on the
  builders' machine under load); its tests: 1.7 to 2.1 s (20 tests, one binary under `tests/`).
- It names `core-pack-api` alone as a normal dependency, plus `serde_json` (the old driver's JSON crate).

## What it is
It fills ONE port, `identity.provider` (offered by `identity`, not landed on `rebuild`: its forms are spelt again in
`src/forms.rs` from its names page and compared byte for byte in a test). It keeps no row, has no verb a person calls,
no kind, no job. Its wire's door is the port it offers, `nativemail.server_api` (read outside; make: effect outside
with `look_up`; close: effect outside), which the base host fills, as `mail`'s wire does: no pack calls it.

## The gate (the brief, section 6)
| # | result | tests |
|---|---|---|
| 1 | NOT PASSED: G19 over the wire (the Gate refuses the first read, `gate.read_outside_not_a_read`; nothing leaves); G27 PART (the make would be a write only as the class of the whole path); "provisioned" waits for `identity` on `rebuild` | `sentence_1_over_the_wire_waits_for_g19_the_gate_refuses_the_host_from_a_setting`; as values: `sentence_1_as_values_the_domain_is_found_then_the_account_is_made_once_and_its_answer_is_unknown`, `the_make_is_the_old_drivers_request_and_carries_no_key` |
| 2 | NOT PASSED: G19, NMAIL-LOOKUP-BODY (a JMAP read-back is a POST with a body; a look-up frame carries none) | as values: `sentence_2_as_values_a_make_whose_answer_was_lost_is_settled_by_prove_and_never_made_twice`, `a_lost_make_is_never_read_as_not_there` |
| 3 | NOT PASSED: NMAIL-VALUE-AT-ROWS; waits for `delivery-policy` on `rebuild` | the table: `the_pace_rows_are_in_the_form_of_delivery_pace` |
| 4 | NOT PASSED: G19 for the close over the wire; `signals` is not built (below); the `identity.signal` row waits for `identity` on `rebuild` | as values: `sentence_4_as_values_release_closes_the_account_and_no_request_destroys`, `sentence_7_no_code_builds_a_request_that_deletes` |
| 5 | PASSED: no address with the key empty, an agent refused by the risky mark, the Owner's set in force and in the list of changes. NOT PASSED: G19 for "requests go to that host only" over the wire (as values: every frame names that host and a login bound to it) | `sentence_5_with_the_server_empty_the_pack_offers_no_address_and_describe_says_so`, `sentence_5_an_agent_holding_setting_set_is_refused_the_risky_key`, `sentence_5_an_agent_that_tries_to_set_the_key_is_refused_and_the_owner_sets_it` |
| 6 | PASSED for this pack's side: no row, no table of its own holds the address, a member without the power reaches neither the entry nor the port's call | `sentence_6_the_pack_keeps_no_row`, `sentence_6_a_member_with_no_power_learns_of_no_mailbox_through_the_filler` |
| 7 | NOT PASSED: G19 (the scan of every row and kept answer after a full provision needs the request to leave); G27 PART. As values: the key is in no body (a frame names the login's handle only) and the login is bound to the server's host alone; no code builds a request that deletes | `the_make_is_the_old_drivers_request_and_carries_no_key`, `sentence_7_no_code_builds_a_request_that_deletes`, `sentence_1_as_values_...` |

The four every pack owes: installed with the core's verb and used (every gate test); close, reopen and tick
(`close_reopen_and_tick_give_the_same_description_once`); a second reader (`sentence_6_a_member_...`); an erase reaches
everything: the pack keeps nothing (`sentence_6_the_pack_keeps_no_row`).

## The class from the body (G27)
Every method of the interface is a POST to one path, the method in the JSON body. Once a row can be written (G19), the
one path is classed with the strictest method used, a write (`wire::STRICTEST_CLASS`); the gets and queries then ask as
a write does. `x:Account/set` with `destroy` is destructive and no code builds it.

## Old lines (details in `PORTED.md`)
| piece | old lines | new |
|---|---|---|
| the server's interface (`stalwart.rs`) | 532 | `wire.rs`, `body.rs` |
| the provisioning of `native_mail.rs` | about 90 of 702 | `body.rs`, `wire::mailbox_parts` |
| address rules (`shared_validate.rs`) | about 75 | `wire::mailbox_parts` |
| the declaration (`native_mail/pack.rs`, `mailbox.rs`) | 346 | `declaration.rs`, `lib.rs` |
| the four caps (`identity_reputation.rs` 36-39) | 4 | `declaration::PACE_BY_STANDING` |
| `stalwart/reputation.rs` | 280 | not carried (below) |

## What stays after an erase
Nothing: the pack keeps no row. What the make and the close leave in the Gate's journal is the Gate's.

## NOT done
- `signals`: the old engine took the server's delivery reports from a report its host handed in
  (`stalwart/reputation.rs`), never from a request to the server; there is no request to port, and `identity` does not
  call `signals` yet. It answers `identity.not_offered`.
- The Gate's own look-up of a make whose send ended unknown: `read_look_up` reads an `x:Account/query` answer as taken
  when it names one account, and cannot tell otherwise (never "not there"); no make frame carries a look-up until
  NMAIL-LOOKUP-BODY. Meanwhile an unknown make is asked of the Owner by the Gate, and `identity` asks `prove`.
- Could a make leave twice? A repeat of one act is the same act to the Gate, and `identity` calls `provision` once per
  request (`prove` after). Two DIFFERENT acts for one address, both run before the first make is sent, would each find
  no account and each journal a make: the pack keeps no row to stop the second. `identity` refuses a second request
  for a held address (`identity.address_taken`); whether the server refuses a second account of one name is not
  proved here (the stand-in counts accounts and does not refuse one). A second reader should weigh it.
- The pace rows and the "always ask" mode row are not brought (NMAIL-VALUE-AT-ROWS): a row brought for `delivery.pace`
  would pace every mail address of the vault.

## Names others lean on
None lean on it. The filler is named `nativemail`; its entries and forms are those of `identity.provider` (published
page `shared/names/native-mail.md`). The server's login handle: `server_login(host)` =
`Id::of(Purpose::new("nativemail.server_login"), &[host trimmed, ASCII lower case])`.

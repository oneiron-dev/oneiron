# NOTES of `nativemail` (crate `pack-native-mail`), third mend run, after the outside reader's third reading

- Lines of Rust: 1,036 code (`lib` 82, `declaration` 97, `forms` 172, `body` 265, `wire` 329, `report` 91), 1,150 tests
  (`src/tests.rs` 391, `src/tests_body.rs` 351, `tests/gate/` 408); for 4,666 old lines of the brief's row (of which
  about 1,550 are ported here, the rest go to `mail`, `identity`, Check-in, or are tests). This run: 237 lines of code
  added and 78 taken out; tests 324 and 84.
- `cargo check -p pack-native-mail` after a one-line edit: 0.26 s; its tests: 1.23 s (`tools/crate_seconds.sh`, on the
  builders' machine under load); 44 tests, one binary under `tests/`.
- It names `core-pack-api` alone of the core (its tests also `core-gate`, `core-grant`, `core-memory`, `core-setting` for
  the list of changes, and `proofs-host`), plus `serde_json` (the old driver's JSON crate) and `url` (the library
  under the old driver's `reqwest::Url`; already in the workspace's lock).

## What it is
It fills ONE port, `identity.provider` (offered by `identity`, not landed on `rebuild`: its forms are spelt again in
`src/forms.rs` from its names page, with the `reference` the lead ordered into its spine run, and compared byte for
byte in a test). It keeps no row, has no verb a person calls, no kind, no job. Its wire's door is the port it offers,
`nativemail.server_api` (read outside; make: effect outside, NO look-up), which the base host fills: no pack calls it.
One entry only the core calls: `nativemail.make_outcome`, where the make's answer is read.

## Where each shape was read from (the evidence rule)
Requests: the old driver (old `crates/oneiron/src/channel_identity_provider/stalwart.rs`) wins where it spoke. The
server's own source is NOT read by this run; where only the second reader's citation of the server's release 0.16.0
names a shape, it is built to that citation and said so, line by line:
- The session: by the second reader's citation of `crates/jmap/src/api/session.rs` 31-58 and 92-115 (and
  `tests/src/jmap/principal/get.rs` 24-61, 195-223), not read by this run: `urn:stalwart:jmap` stands in the signed-in
  account's `accountCapabilities` and in `primaryAccounts`, not among the top-level `capabilities`. The old driver
  looked for all four at the top level (old `stalwart.rs` 157-167); the pack now asks the top level for core, mail and
  submission only, and the management capability on the account `primaryAccounts` names. The `using` of every POST
  stays the old driver's four (old `raw_call`): the check of the session and the `using` list are apart.
- The account of every registry call: the old driver sent the literal `"0"` (old `stalwart.rs` 204, 274-290). By the
  second reader's citation of `crates/jmap/src/api/request.rs` 349-357, 440-448, 554-563, 687-690 and
  `crates/common/src/auth/access_token.rs` 473-477, not read by this run, `"0"` is a literal id and a call needs
  membership of it: every call now names the session's management account. A call on an account the login is no
  member of answers `forbidden` (by the citation of `crates/jmap/src/api/auth.rs` 31-39, not read by this run): the
  pack's word `not_manager`.
- A query page: by the second reader's citation of `crates/jmap/src/api/query.rs` 33-68, not read by this run, the
  server may clamp the asked `limit` and names the effective one in its answer; `total` is RFC 8620 5.5. No
  `canCalculateChanges` is written by the stand-in (the citation; RFC 8620 5.5 names it, the pack reads neither).
- States: hex (by the citation of `crates/jmap-proto/src/response/mod.rs` 164-166, not read by this run): `1f`.
- The set: by the citation of `crates/jmap/src/registry/set.rs` 294-309, 618-650, 869-879, not read by this run, and
  NO answer of the release was captured: each invalid property on its own (`invalidProperties`, one property), the
  name and the domain one key, a conflict `primaryKeyViolation` naming `objectId` and `properties`. The made-up value
  `["name", "domainId"]` of `properties` is the stand-in's, not a captured one. An update or a destroy is NO route of
  the stand-in (a fixture failure, 500 "not a route"), never claimed as the provider's answer; a get without `ids` too.
- The well-known path redirects and is never asked; the interface is routed with and without the final slash (both by
  the second reader's citation of `crates/http/src/request.rs`, not read by this run).

## The gate (the brief, section 6): each sentence as the third reader reads it
| # | result | need | what the named tests witness, and what they do not |
|---|---|---|---|
| 1 | NOT PASSED | G19, G27; `identity` not on `rebuild` | `the_gate_refuses_the_first_read_to_the_host_a_setting_names_and_nothing_leaves` witnesses the Gate's exact refusal and zero requests and accounts at the stand-in. `the_provision_reads_session_domain_and_account_then_journals_one_make` and `every_registry_call_names_the_management_account_the_session_gave` record SCRIPTED calls: no Write on the wire, no `provisioned` row. G19: the host is a Setting's value (the broker matches a literal host); G27: reads need a listed Read and every request is a POST to one path |
| 2 | NOT PASSED | G19, G27; real `identity` | `a_provision_asked_again_finds_the_derived_account_and_journals_no_make` reads a preloaded scripted server; `prove_never_holds_with_no_reference_nor_on_a_server_changed_since_the_make` checks refusals and zero reads; `the_owners_server_setting_stands_after_reopen_and_ticks` only rereads a Setting. No dropped make reply, recovery tick, counted server account or recovered row. `LookUpFrame` has no body (NMAIL-LOOKUP-BODY); `identity`'s `prove` does not settle the Gate's intent (the Gate takes its CannotTell path with `look_up: false`) |
| 3 | NOT PASSED | NMAIL-VALUE-AT-ROWS, G181 | `the_pace_rows_are_values_in_the_row_form_of_delivery_pace` asserts maps and 25/100/50/10 only. `KeyValue` has no selector and `Declaration.values` is not filled; the delivery hook only Continues and the Gate refuses a hook's Ask. No 26th or degraded 11th send waits |
| 4 | NOT PASSED | no close that keeps the mail is known; no report road; no `identity.signal` writer on `rebuild` | `release_sends_nothing_and_answers_not_offered` (a caller refusal, zero scripted calls), `no_request_this_wire_builds_destroys_or_updates` (values), the report tests (pure). No server close, bounce or stored signal is observed |
| 5 | PART | G19 | PASSED parts: `sentence_5_with_the_server_empty_the_pack_offers_no_address_and_describe_says_so` (real Gate, stand-in offerer); `sentence_5_an_agent_is_refused_the_key_and_the_owners_change_is_in_the_list_of_changes` (the general-power refusal, one decoded Owner change row); `sentence_5_an_agent_holding_setting_set_is_refused_the_risky_key` (the actor is given only general Setting power by the test's set-up; the exact risky refusal). NOT PASSED: receipt at the configured service only, a second service seeing none |
| 6 | NOT PASSED | G19; `identity`'s address row and `identity.read` | `the_pack_declares_no_kind_and_stores_no_row_of_its_own` checks the declaration and the pack's table prefix after an unreached provision, no erase; `a_member_without_the_powers_is_refused_the_entry_and_the_port` takes any refusal and has no mailbox (direct filler calls are CoreOnly, even for an Owner) |
| 7 | NOT PASSED | G19, G27 | `the_make_frame_is_the_old_drivers_body_and_names_the_login_only_by_its_handle` checks a handle and no authorization header; `no_request_this_wire_builds_destroys_or_updates` checks frames, not the service's log. The made-up key is never bound: no custody, receipt or replay scan |

`an_agents_provision_under_the_defaults_is_held_and_nothing_leaves` is NOT counted as a sentence's pass: the test gives
the agent the powers and confirms the first ask through the Owner's helper; it now checks the one open ask is of the
class `outbound_send` (the filler's make, not the caller's reversible ask) and that no request left. The class itself
is `provision_is_declared_one_way_and_not_reversible_work`.

## The class of `provision`
`checkin.class.outbound_send`, `Undo::OneWay`: the core's own precedent (`secret.use`, a request that leaves under a
kept login and cannot be called back). The lead's line for this run: it stands; no class of its own is asked for.

## The binding of a mailbox
- `provision` makes ONLY the local part derived for the identity (`mail-` and 32 hex digits, the first 16 bytes of
  the identity's hash; old `address_for_identity`, `mailbox_local_part`); another name is refused
  `nativemail.name_not_derived` before anything is read or journalled.
- `Held` (of `provision` AND of `prove`) carries `MailboxReference { server, account }` (old receipt
  `stalwart:<instance>:<account>`, old `stalwart.rs` 298, 405-419). `Unknown` carries it with the account empty.
  NEW this run (HIGH 3, the lead's ruling): `Proved::Held { login, reference }`, the reference at its END, of the
  account CHECKED. The offerer keeps it on the address row when it settles and hands it back at every later `prove`.
- `prove`: a reference of another server than the one named now is refused `nativemail.other_mailbox` before any
  read; an EMPTY reference is never `Held` (nothing is read); a reference that names an account REFUSES a different
  account at the same derived address ("the mailbox at this address is not the one that was made"), holding nothing
  (`prove_hands_back_the_checked_account_and_refuses_its_replacement_later`); a reference from `Unknown` holds the
  derived mailbox only, and hands back the reference of the account it found.
- A get's answer must carry the id asked for: an account object with no id or another id is refused before anything
  binds it (MED 8); a domain object not asked for is refused (its twin).
- The reference is at most 512 bytes and has no control character (old `native_mail.rs` 305-309).

## The domain (MED 5, the lead's ruling)
A second key `nativemail.domain` (Text, default empty, RISKY, the places of `nativemail.server`). Set: the asked domain
must equal it and the server's list must hold it, eligible, by its exact name (another eligible domain beside it is
no bar); its registry id is read back at each provision, never kept. Empty: the server's list must hold exactly ONE
eligible domain and it must be the asked one. In both: a page that may be cut short is no list: as long as the asked
limit (16), as long as the lower `limit` the server answers, or shorter than its `total`: `domain_unfit`
(`a_server_that_clamps_its_query_page_makes_nothing`, `a_query_page_that_may_be_cut_short_is_no_list`).

## A request made twice (MED 4, the lead's ruling)
No row of this pack. The offerer holds "a make was journalled under this key" on its address row and calls `prove`
before it ever calls `provision` again for that key. In this pack: the make's creation id is made from the request's
key (`m` and its first 16 bytes in hex), never a clock, so the same request makes the same bytes and the answer names
the request's creation. JMAP's creation id is scoped to one request (RFC 8620 5.3): it does NOT make the server take
two requests as one. An account query's empty page is "no account yet" only when the page is whole. What a second
request can still do: it can leave (a second `x:Account/set`); the server's unique key on name and domain refuses it
(`primaryKeyViolation`), so no second mailbox is made; its outcome entry reads `NotCreated`.

## The make's answer (MED 7, the lead's ruling)
`provision` names `nativemail.make_outcome` in `on_outcome`: a READ entry only the core calls (no guarded effect,
never held, no row, no call). It reads the set's answer: `created` of the ONE creation with an id: `Created` (nothing to
keep: `prove` reads the account back and the reference binds it); `notCreated`, a set error, a status that is no
success, or an answer not read: `NotCreated` with the word; no answer: `NoAnswer`
(`the_makes_answer_is_read_and_a_200_with_not_created_made_nothing`: an HTTP 200 with `notCreated` made nothing).
The offerer is NOT told: `identity.signal.note` carries a delivery, bounce, complaint or reply of a row, not "this make
made nothing", and is not bent to it (NAMES-GAP[channel-identity] in LEAD.md, with the form needed). The address stays
unknown until `prove`. The Gate's own verdict still records a 200 as sent: NMAIL-EFFECT-ANSWER.

## What is NOT carried from the old driver
- A NAMED mailbox (MED 6): the old driver made and receipted named mailboxes (old `stalwart.rs` 272-299, 405-419;
  `native_mail.rs` 300-318). Refused here (`nativemail.name_not_derived`) until the make's answer can be bound to the
  request in the Gate's verdict: NMAIL-EFFECT-ANSWER. A safe refusal, not support for the old mode.
- The run mode (test or live), the HTTP client, its redirect policy, 30 s limit and 16 MiB bound: the base host's.

## The old identity check of a report (MED 9)
Ported as values in, values out in `report.rs` (`report_fits(report, &OwnIdentity, domain, &Told)`), old
`stalwart/reputation.rs` 158-184, one test per old refusal: the identity's OWN facts decide (`OwnIdentity { id,
platform, address, delegated }`, read by the writer from the identity's row, never from the report): a platform that
is not email, a delegated account, an own address off the server's domain or another identity's derived mailbox, and
a report whose address is not the identity's own, are refused
(`a_report_is_told_only_of_the_identitys_own_email_mailbox_on_the_servers_domain`); the evidence must resolve to the
named record (`Told.evidence_record`, the id of the record the writer found; none or another: refused,
`a_report_without_verified_evidence_is_refused`). Then, unchanged: whole (old 71-75), not stale (210-219), not erased
(236-240), not reused (241-245), one key per identity and observation (225-235). No producer reaches it yet:
`identity.signal` is not on `rebuild`, no road brings a report; `signals` answers `identity.not_offered`.

## Old lines (details in `PORTED.md`)
| piece | old lines | new |
|---|---|---|
| the server's interface (`stalwart.rs`) | 532 | `wire.rs`, `body.rs` |
| the provisioning of `native_mail.rs` | about 90 of 702 | `body.rs`, `wire::mailbox_parts`, `wire::derived_local_part` |
| address rules (`shared_validate.rs`) | about 75 | `wire::mailbox_parts` |
| the declaration (`native_mail/pack.rs`, `mailbox.rs`) | 346 | `declaration.rs`, `lib.rs` |
| the four caps (`identity_reputation.rs` 36-39) | 4 | `declaration::PACE_BY_STANDING` |
| the report's rules (`stalwart/reputation.rs` 24-41, 66-77, 158-245) | about 125 of 280 | `report.rs` |

## The provision intent's rules (the first reading's MED 17)
Old `shared_validate.rs` 84-118 (called by old `native_mail.rs` 300-304) required an identity bound to an agent, whose
address is its own row's, of the platform email and a dedicated shape. The lead's ruling: no new field; the old rule
stands at the OFFERER: `identity` refuses a binding that is not an agent's and an address that is not its own row's
before it calls `provision` (ordered into its spine run). This pack keeps its own checks of the platform `email` and
the shape `own_address`; the place is marked `NAMES-GAP[channel-identity]` in `body::provision`.

## What stays after an erase
Nothing: the pack keeps no row. What the make leaves in the Gate's journal is the Gate's.

## NOT done
- The Gate's verdict on the make follows the status, not the body: NMAIL-EFFECT-ANSWER (the outcome entry reads the
  body after the verdict and cannot tell the offerer: NAMES-GAP[channel-identity]).
- The pace rows and the "always ask" mode row are not brought (NMAIL-VALUE-AT-ROWS, G181); `pace_rows` and
  `report.rs` are reached by unit tests only until their contracts land.
- The byte test compares hand-built bytes, not `identity`'s own types: `channel-identity` has not landed.
- The path's final slash is dropped from every same-origin advertised path, not only the `/jmap/` alias: kept so,
  since a frame's path with a final slash meets NMAIL-PATH-SLASH; old `connect` required `downloadUrl`, and the rule is
  kept (a mend drops no rule of the old code), though only `mail`'s fetch uses it.

## Names others lean on
None lean on it. The filler is named `nativemail`; its entries and forms are those of `identity.provider` plus the
`reference` at the end of `Provisioned::Held`, `Provisioned::Unknown`, `Proved::Held`, `ProveRequest` and
`ReleaseRequest`. Its keys: `nativemail.server`, `nativemail.domain` (both RISKY, vault and machine). Its entry only
the core calls: `nativemail.make_outcome` (`OutcomeTold` in, `MakeRead` out). Failure words of `Provisioned::Failed`
include `not_manager`. The server's login handle: `server_login(host)` =
`Id::of(Purpose::new("nativemail.server_login"), &[host trimmed, ASCII lower case])`, bound once for each of
`nativemail.provision` and `nativemail.prove` (`skills/setup/SKILL.md`).

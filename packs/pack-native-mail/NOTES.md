# NOTES of `nativemail` (crate `pack-native-mail`), run 10, after landing 91

- RUN 10 (a mend run of the second reading of run 9): (1) SENTENCE 2 through the base host: the stand-in server makes
  the account and loses the make's answer (the connection closes with no byte); after a close, a reopen and ticks the
  Owner's `prove` through the stand-in offerer reads the account back (`Held`), the server holds ONE account, and a
  `provision` asked again sends no second make
  (`sentence_2_a_make_whose_answer_is_lost_is_proved_after_a_reopen_and_never_sent_again`). (2) SENTENCE 7: in the
  door with the login bound, no request's body holds the login's bytes or asks an update or a destroy, and no stored
  row (the kept answers and `gate.receipt` among them) and no receipt holds them (`Vault::tables_holding`). (3) A told
  outcome now ALWAYS deletes the make's row (found by the key the answer names, or by the act and number it keeps); the
  offerer is told only on a conclusive read; a told doubt leaves no row. (4) The stand-in offerer of the doors now
  fills `make_told`: before, every tick after a make was refused `gate.not_a_filler` and the row stayed, unseen; the
  door with the login bound now asserts no tick refuses anything and the told make's row is gone.
- REQUESTS SINCE LANDING 90: a request of the pack leaves ONLY under a row of its own `d.requests` (the Gate's
  `gate.request_not_declared`). With the Owner's login kept, bound and named (`nativemail.login`) and the two rows
  declared, the session GET and the make's POST DO leave, to the binding's destination alone; the core never sends
  the make again (`never_sent_again`). No line here says a request waits on G19: the rows at the bound login's
  destination meet it for this pack.

- RUN 9 (the rows at the bound login's destination; they need the Gate of c-gate-22, which holds a request with a kept
  login to its own pack's rows): the pack declares TWO rows at `RequestShape::BOUND_LOGIN_DESTINATION`, `GET
  /jmap/session` and `POST /jmap` (the session's `apiUrl` of the server's release 0.16.0, `/jmap/`, without its final
  slash), BOTH Read: the reads go through the read door, which takes only a row sorted Read, and the make is a POST to
  the same path with its method in the JSON body, so no row sorts it apart (G27; the make's class is its verb's,
  `outbound_send`, one-way). A shape with no row (no login, another host, the session's download or upload path,
  another method or path) is refused `gate.request_not_declared` and nothing of it leaves
  (`every_shape_the_wire_builds_fits_a_row_at_the_bound_logins_destination_and_no_other_does`). A server whose
  `apiUrl` is not `/jmap/` is refused the same way.
- RUN 9, two faults the first door through the base host found (each red before its mend): (1) NMAIL-LOGIN-HANDLE: the
  pack named its login by a handle derived from the host, but the core gives a kept value its own id at `secret.put`,
  so with the login kept and bound the session read was refused `gate.secret_record_missing`; a third RISKY key,
  `nativemail.login`, now holds the id the put answered (hex of its stored form) and every request names it; the
  binding's account stays `server_login(host)`; empty, `provision` and `prove` send nothing. (2) The make's kind
  declared its form's name as its table while the body writes in `nativemail.make`: the first make to reach a commit
  was refused `gate.not_your_table`; the kind's table is the row's. Door:
  `with_the_login_bound_each_request_fits_its_row_and_goes_to_the_bindings_destination` (the session GET and four
  POSTs leave to the binding's host alone, the login placed by the broker; the stand-in makes ONE account).

- Lines of Rust: 1,209 code (`lib` 101, `declaration` 114, `forms` 202, `body` 339, `wire` 362, `report` 91), 1,547
  tests (`src/tests.rs` 406, `src/tests_body.rs` 574, `tests/gate/` 567); for 4,666 old lines of the brief's row (of
  which about 1,550 are ported here, the rest go to `mail`, `identity`, Check-in, or are tests). Run 10: 30 lines of
  code added and 26 taken out; tests 120 and 34.
- `tools/test_change.py pack-native-mail` on the builders' machine: build 0.3 s after the change, run 0.5 s; 55 tests
  (43 in the crate, 12 in the one binary under `tests/`).
- It names `core-pack-api` alone of the core (its tests also `core-gate`, `core-grant`, `core-memory`, `core-setting` for
  the list of changes, and `proofs-host`), plus `serde_json` (the old driver's JSON crate) and `url` (the library
  under the old driver's `reqwest::Url`; already in the workspace's lock). DEV-DEPENDENCY since this run: the landed
  offerer `pack-channel-identity` (its `MakeTold` form and its port's names are compared byte for byte; one gate door
  installs it and drives this filler through its `identity.request`).

## What it is
It fills ONE port, `identity.provider` (offered by `identity`, on `rebuild` since landing 58: its forms are the types of
`forms-channel-identity`, the crate `identity` publishes them in; `make_told` is compared byte for byte with the
offerer's own type). It keeps ONE row per make whose outcome is not known yet (`nativemail.make`, keyed by the
make key: the journalled request and the reference naming the server only; no account, no address, no name), deleted
in the commit that tells the outcome; it has no verb a person calls, no job. Its wire's door is the port it offers, `nativemail.server_api` (read outside; make: effect outside, NO look-up),
which the base host fills: no pack calls it. One entry only the core calls: `nativemail.make_outcome`, where the make's
answer is read, told to the offerer (`identity.provider.make_told`) and kept as that act's answer, and the row goes.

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

## The gate (the brief, section 6): each sentence, from the tests at 75e9fa88 (run 10)
| # | result | need | what the named tests witness, and what they do not |
|---|---|---|---|
| 1 | PART | G27 | RUN 9: `with_the_login_bound_each_request_fits_its_row_and_goes_to_the_bindings_destination`: through the base host the provision reads the session, the domain and the account and makes ONE account at the stand-in, every request under its row and the login placed; the make is sorted Read, not Send (G27). `the_real_offerers_request_reaches_this_filler_and_with_no_login_named_nothing_leaves`: through the REAL offerer, with no login named, nothing leaves. `the_provision_reads_session_domain_and_account_then_journals_one_make` and `every_registry_call_names_the_management_account_the_session_gave` record the same calls at a scripted core. |
| 2 | PASSED | (the Gate's own look-up waits on NMAIL-LOOKUP-BODY) | RUN 10: `sentence_2_a_make_whose_answer_is_lost_is_proved_after_a_reopen_and_never_sent_again`: through the base host the make leaves once, its answer is lost, the vault is closed, reopened and ticked (no tick refuses anything; the told doubt deletes the make's row), the outcome is looked up through `prove` (asked by the Owner through the stand-in offerer, with the reference the provision handed back): `Held`; the stand-in server holds ONE account, and a `provision` asked again reads it back as `Held` and sends no second make. Asked again BEFORE an outcome is told it sends nothing at all (`a_provision_asked_again_under_one_key_sends_nothing_and_answers_from_the_makes_row`, a scripted core). What the door does not do: the Gate's own look-up after a lost answer (`LookUpFrame` has no body: NMAIL-LOOKUP-BODY), and the real offerer's own job asking `prove` (no door of the real offerer binds and names the login yet) |
| 3 | NOT PASSED | NMAIL-VALUE-AT-ROWS, G181 | `the_pace_rows_are_values_in_the_row_form_of_delivery_pace` asserts maps and 25/100/50/10 only. `KeyValue` has no selector and `Declaration.values` is not filled; the delivery hook only Continues and the Gate refuses a hook's Ask. No 26th or degraded 11th send waits |
| 4 | NOT PASSED | no close that keeps the mail is known; no report road; no `identity.signal` writer on `rebuild` | `release_sends_nothing_and_answers_not_offered` (a caller refusal, zero scripted calls), `no_request_this_wire_builds_destroys_or_updates` (values), the report tests (pure). No server close, bounce or stored signal is observed |
| 5 | PART | (none since run 9) | PASSED parts: `sentence_5_with_the_server_empty_the_pack_offers_no_address_and_describe_says_so` (real Gate, stand-in offerer); `sentence_5_an_agent_is_refused_the_key_and_the_owners_change_is_in_the_list_of_changes` (the general-power refusal, one decoded Owner change row); `sentence_5_an_agent_holding_setting_set_is_refused_the_risky_key` (the actor is given only general Setting power by the test's set-up; the exact risky refusal). NOT PASSED: a door for a receipt at the configured service only and a second service seeing none is not written (the rows and the binding route it since run 9) |
| 6 | NOT PASSED | NMAIL-ROW-WITH-ADDRESS | no erase door is written (run 9 reaches a make through the base host, not an erase); `the_pack_declares_one_kind_and_keeps_no_row_while_no_make_leaves` checks the one kind and the pack's table prefix after an unreached provision, no erase (it reaches no make, so it says nothing of the make's row); the make's row is reached by no erase of the address, holds no account and goes at EVERY told outcome (run 10); NMAIL-ROW-WITH-ADDRESS is needed only for the row of a make whose outcome is never told (`a_made_make_is_told_and_its_row_naming_no_account_is_deleted_in_that_commit`, scripted core); `a_member_without_the_powers_is_refused_the_entry_and_the_port` takes any refusal and has no mailbox (direct filler calls are CoreOnly, even for an Owner) |
| 7 | PART | G27 | RUN 10: `with_the_login_bound_each_request_fits_its_row_and_goes_to_the_bindings_destination`: the made-up key is kept and bound by the Owner; the stand-in sees it placed by the broker on every request, all to the binding's host; no request's body holds it; no stored row (the kept answers, `gate.receipt` and the journal among them) and no receipt holds its bytes; no body asks an update or a destroy of an account. `the_make_frame_is_the_old_drivers_body_and_names_the_login_only_by_its_handle` and `no_request_this_wire_builds_destroys_or_updates` check the frames. Left: a request's class read from its body (G27: the make is sorted Read, so a body-borne destroy would not be sorted destructive by the Gate) |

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

## A request made twice (MED 4; mend run 7, the lead's line 2)
The offerer provisions ONCE per make key and asks `prove` for an unknown outcome (its page, item 2: "Called again
under a key you hold a row for: journal nothing, answer from that row"). This pack now holds that row: `provision`
writes `nativemail.make/<make key>` in the batch of the act that journals the make (`Expected::Absent`), and a
`provision` asked again under the key sends NO request (no read, no second `x:Account/set` for the server's unique key
to refuse) and answers the first `Unknown` from the row while it stands
(`a_provision_asked_again_under_one_key_sends_nothing_and_answers_from_the_makes_row`). Since mend run 8 (the lead's
ruling) the row keeps no account: once the outcome is told it is deleted, and a `provision` asked again under the key
reads the server back, as `prove` does (`a_made_make_is_told_and_its_row_naming_no_account_is_deleted_in_that_commit`).
The core never sends the make again when nobody can tell of it (`Declaration::never_sent_again`, landing 70: the old
no-blind-retry rule, FIX 4747; `the_make_is_declared_never_sent_again`). The creation id is `m` and the make key's stored form in hex (67 characters), never a clock.
JMAP's creation id is scoped to one request (RFC 8620 5.3): the row, not the id, keeps a second make from leaving.

## The make's answer (MED 7; the open MED of the READY file; mend run 7, the lead's line 1)
`provision` names `nativemail.make_outcome` in `on_outcome`: a WRITE only the core calls, as an act of the pack's own
(class `standing_grant_work`, never held, no guarded effect). It reads the set's answer and finds the make key in this
wire's creation id; with the make's row standing for the very request the core tells of (its act and number), it calls
`identity.provider.make_told` (declared with `.calling(...)`, filled by `identity`), as
the offerer's page, item 6, says:
- the server's `created` for the creation: `made: true` (the offerer then asks `prove`, which reads the account back);
- its `notCreated` for the creation: `made: false` with the server's set-error type, the server's proof that nothing
  was made (the offerer's row reads `NotMade`; the reservation is given up);
- a method-level `error` for the make's call of any type but `serverPartialFail` (mend run 8, line 2): RFC 8620 3.6.2
  says such a method changed nothing, so it is the server's proof that nothing was made: `made: false` with the
  error's type, for the make whose row keeps the act and number the core tells of (the answer names no creation);
- a `notCreated` of type `primaryKeyViolation` (mend run 8, line 4: an account of the derived name EXISTS, two makes
  raced or the read-back missed it): NOTHING is told (never "not made"), the row goes, and the offerer's `prove` reads
  the account back. The type (`wire::NAME_TAKEN`) is the server's own, as the second reading names it (not RFC 8620's,
  not in the old code): UNCHECKED, no run of this pack read the server's source or captured its answer;
- the offerer refuses `make_told` with `identity.no_such_address` (mend run 8, line 3: its own settle already proved
  the address, or it is gone): the outcome ends DONE, the read kept as the entry's answer and the row deleted; any
  other word of the offerer's stays the entry's refusal and the row stays;
- once told (or on those two words), the row is DELETED in that same commit; the read is the act's answer;
- a doubt (no answer, not confirmed, a partial failure, a status that is no success, an answer that names no creation
  of this wire): NOTHING is told and the row is DELETED all the same (run 10, the ruling: a told doubt never leaves the
  row for good); an answer for another request of the core's leaves this request's row as it was. NAMES-GAP[channel-identity]: `MakeTold`
  has no form for a doubt (proposed: `doubt: bool` at its END, `#[serde(default)]`); its page's `identity.settle`
  asks `prove` again (up to `identity.settle.reads`), and `prove` never answers `NotHeld`.
Doors: `a_made_make_is_told_and_its_row_naming_no_account_is_deleted_in_that_commit`,
`a_refused_make_is_told_not_made_and_a_doubt_tells_nothing_and_the_row_goes`,
`a_make_refused_as_a_whole_call_is_told_not_made_and_a_partial_failure_tells_nothing` (both red on the old body, run 10),
`an_offerer_that_already_settled_the_address_ends_the_told_outcome_done_and_the_row_goes`,
`a_make_refused_because_the_account_exists_tells_nothing_and_the_row_goes`,
`make_told_is_the_offerers_operation_and_form_byte_for_byte` (all at the body with a scripted core; mend run 8's four
were red before their mends). THROUGH THE REAL OFFERER they are NOT reached: no door of the real offerer binds and names
the login yet. Through the base host with the stand-in offerer (run 10): a `created` is told through `make_told` and
the row goes (the door with the login bound); a lost answer is a told doubt and the row goes (sentence 2's door). The Gate's own verdict still records
a 200 as sent: NMAIL-EFFECT-ANSWER. Landing 61's rule: `make_told` is a fill inside the pack's own act, asked of
nobody, never held; the held make of `provision` builds its request from the act's input and the server's reads
alone (the make's row is read only to answer WITHOUT a request).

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
The row of a make, `nativemail.make/<make key>`, only while the make's outcome is not known: the journalled request
(act, number) and the reference naming the server of now with an EMPTY account. No account id, no address, no name,
no word of a person (the lead's ruling, mend run 8). The outcome entry deletes it at EVERY told outcome (run 10),
telling the offerer only on a conclusive read. It is reached by no erase of
the address (NMAIL-ROW-WITH-ADDRESS: the filler cannot name the offerer's address row as its source, its view does
not give it, and the offerer's kind cannot name this kind). What can still be left after an erase is the row of a
make whose outcome is NEVER told: the act's id, its number and the server's host, nothing of a person. Only for that
row is NMAIL-ROW-WITH-ADDRESS needed (sentence 6). The account id the server made is the outcome entry's answer, in the Gate's journal, which is the
Gate's.

## NOT done
- The Gate's verdict on the make follows the status, not the body: NMAIL-EFFECT-ANSWER (the outcome entry reads the
  body after the verdict and tells the offerer since mend run 7).
- The lead's line 3 (one whole door with the real offerer: request, provision, make, outcome, `make_told`, bound and
  proved, release, erase): NOT DONE past the make (run 9 reaches it through the base host with the stand-in offerer); release sends nothing (no close known);
  the make's row of a make whose outcome never comes would stay after the erase, holding nothing of a person
  (NMAIL-ROW-WITH-ADDRESS).
- `describe` says nothing of a derived local part (`identity`'s form has no field yet: its NAMES-GAP[native-mail]);
  named mailboxes stay refused (NMAIL-EFFECT-ANSWER).
- The pace rows and the "always ask" mode row are not brought (NMAIL-VALUE-AT-ROWS, G181); `pace_rows` and
  `report.rs` are reached by unit tests only until their contracts land. `report.rs` (91 lines) WAITS: no body calls
  it until a road for reports (`identity.signal`) exists; `signals` answers `identity.not_offered`.
- OPEN (LOW of the second reading of run 9): `describe` offers `own_address` once `nativemail.server` is set, even
  with `nativemail.login` empty, and `provision` then answers `identity.not_offered`. Not mended here: the offerer's
  `identity.reserve` calls `describe`, and its pinned door (`real_filler.rs` of `pack-channel-identity`) reserves
  with the server set and no login named; offering no shape without a login would turn that door red.
- The byte test of the other operations still compares hand-built bytes; only `make_told` is compared with the
  offerer's own type (next run: the rest, now that `pack-channel-identity` is a dev-dependency).
- The path's final slash is dropped from every same-origin advertised path, not only the `/jmap/` alias: kept so,
  since a frame's path with a final slash meets NMAIL-PATH-SLASH; old `connect` required `downloadUrl`, and the rule is
  kept (a mend drops no rule of the old code), though only `mail`'s fetch uses it.

## Names others lean on
None lean on it. The filler is named `nativemail`; its entries and forms are those of `identity.provider` plus the
`reference` at the end of `Provisioned::Held`, `Provisioned::Unknown`, `Proved::Held`, `ProveRequest` and
`ReleaseRequest`. Its keys: `nativemail.server`, `nativemail.domain`, `nativemail.login` (all three RISKY, vault and machine). Its entry only
the core calls: `nativemail.make_outcome` (`OutcomeTold` in, `MakeRead` out; calls `identity.provider.make_told`).
Its one kind: `nativemail.make` (read by nobody else; its form `MakeRow { act: Id, number: u32, reference: Vec<u8> }`
since mend run 8, the field `read` taken out). Failure words of `Provisioned::Failed`
include `not_manager`. The server's login handle: `server_login(host)` =
`Id::of(Purpose::new("nativemail.server_login"), &[host trimmed, ASCII lower case])`, bound once for each of
`nativemail.provision` and `nativemail.prove` (`skills/setup/SKILL.md`).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: Only the mailbox this pack derives for an identity (mail- plus 32 hex digits) is ever made on the vault's mail server. Guard: `tests_body::a_provision_of_a_name_that_is_not_derived_is_refused_before_any_make`. Break: in `src/body.rs`, `provision`, `if matches!(wire::mailbox_parts(&asked.address, asked.identity), Ok((name, _)) if name != derived) {` becomes `if false && matches!(wire::mailbox_parts(&asked.address, asked.identity), Ok((name, _)) if name != derived) {`.
- **read/write beyond grant**: A derived mail-<hex> local part may be used only for the identity it was derived from. Guard: `tests::a_report_is_told_only_of_the_identitys_own_email_mailbox_on_the_servers_domain`. Break: in `src/wire.rs`, `mailbox_parts`, `&& local != derived_local_part(identity)` becomes `&& false`.

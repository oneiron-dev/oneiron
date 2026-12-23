# identity (`pack-channel-identity`): notes of the builder

Which outside address or number speaks for whom: how someone of the vault comes to hold one, which one stands on a
thread, how a binding ends. Five runs made it: the pure rules ported ahead (`PORTED.md`), a first body with its gate
tests, a spine run (the port's forms the fillers asked for, the offerer's checks), the FIRST MEND RUN after a
second reading of the spine (this page's section "What the mend run changed"), and a SECOND MEND RUN of 45 minutes
after a reading of the first (the section "What the second mend run changed"), and a SHORT RUN of 35 minutes after
the core's landing that tells a hearer a plain row read by the readers of its sources (the section "What the run
after the hearing landed changed"), and a SHORT MEND RUN of 25 minutes that made `identity.select` read the frame
and the bytes the landed channels pack sends (the section "What the run that reads channels' select changed"; the
table of the gate is of its tip).

## The three numbers (on the builders' machine, load about 30 on 30 threads)

- Lines of Rust: 3,268 code (with doc comments) in 14 files, 2,199 tests (454 beside the ported modules, 218 in
  `src/tests.rs`, 1,527 in `tests/identity/`). The second mend run added 125 lines of code and took out 32, and
  added 210 lines of tests and took out 33. The old code it stands for: 11,020 lines, tests apart (table below).
- `cargo check -p pack-channel-identity` after a one-line edit: 0.54 s and 0.45 s (load about 30). Its tests, built
  and run by `tools/test_change.py`: 2.6 s warm at load 33 (72 tests: 39 pure, 33 through the base host).
- No outside crate. One more dev-dependency: `pack-native-mail`, the real filler of the port, for one test.
- The run after the hearing landed added 112 lines of code (70 of them the new `src/heard.rs`) and took out 6, and
  added 149 lines of tests (`tests/identity/heard.rs`): 3,374 code, 2,348 tests. One more dev-dependency,
  `pack-channels`, the pack whose deliveries are heard. Its seconds are in that run's section.
- The run that reads channels' select added 31 lines of code and took out 6, and added 92 lines of tests and took
  out 32. Its tests by `tools/test_change.py`: 10.1 s at a load over 100 (75 tests: 39 pure, 36 through the base host).

## The gate, sentence by sentence

| # | the sentence | state | the test (`tests/identity/`), or the need |
|---|---|---|---|
| 1 | a person binds an account they have; select gives it by a rule row; the passport is written at the first send; the send asks; no rotate, no hold; unbind takes the login out of custody | NOT PASSED: G18 (custody), G172 (the send's ask) | what holds: `a_person_binds_an_account_they_have_select_gives_it_by_a_rule_row_a_pin_writes_the_passport_it_is_never_held_back_and_after_the_unbind_nobody_speaks` (no verb rotates any address) |
| 2 | after the rule row is changed a send on the same thread goes under the old mask; two machines leave one passport | PASSED FOR A THREAD THAT HAS A PASSPORT, through the base host with the real channels pack; PART as the design means it: the passport of the doors is written by a call of `identity.pin`, because the landed `channels.send` writes none at a first send and names no relationship (sentence 1's "the passport is written at the first send" is two packs' names: the lead's line CHID-L2) | `after_the_rule_row_is_changed_a_send_of_the_real_channels_pack_on_the_same_thread_goes_under_the_passports_address` (`heard.rs`), `after_the_rule_row_is_changed_select_on_a_thread_with_a_passport_still_gives_the_passports_address`, `two_machines_that_pin_first_on_one_thread_with_two_addresses_leave_one_passport` |
| 3 | a send by someone whose Grant does not name the address is refused by the Gate before any filler is called | NOT PASSED: G20 | what holds: `an_address_that_speaks_for_another_person_is_never_selected_for_a_caller_and_an_address_has_one_holder` |
| 4 | one request at the provider; requested, provisioned on the outcome, bound; an unknown outcome is looked up through `prove`; asked once after a close, a reopen and a tick | PASSED against the test provider (its entry's calls are counted, not only its makes); against the real filler the usual request reserves one row, opens its make and is stopped at the filler's first read of its server: an account made, `provisioned`, `bound`, the look-up through `prove` and the count are not reached there (its need G19) | against the real filler: `the_usual_request_against_the_real_filler_reserves_one_row_opens_its_make_and_stops_at_the_fillers_first_read_of_its_server_and_asked_again_it_reserves_no_second_row`; against the test provider: `a_request_makes_one_request_at_the_provider_the_address_is_requested_then_provisioned_on_the_outcome_then_bound_an_unknown_outcome_is_looked_up_through_prove_and_after_a_close_a_reopen_and_a_tick_the_provider_was_asked_once`; `real_filler.rs` |
| 5 | a released address is held back; another agent's request inside the hold answers `identity.held_back`; what arrives is routed; an agent cannot shorten the hold, the Owner can, the change is listed | PART: all but "what arrives is still routed" (no message arrives in any test: the READ of who would be handed it names the last holder) | `a_released_address_of_the_vaults_own_is_held_back_a_request_for_it_for_another_agent_inside_the_hold_answers_identity_held_back_the_route_read_still_names_its_last_holder_an_agent_cannot_shorten_the_hold_the_owner_can_and_the_change_is_in_the_list_of_changes` |
| 6 | deliveries heard from `channels` and `mail` are written as signals; bounces over 20 per mille constrain; `delivery-policy` reads that standing | NOT PASSED, PART. BUILT AND PROVED: the hearing of `channels`, with the REAL send: the real channels body sends under the address `identity.select` answers, its one delivery is heard once and written as one signal; and bounces over 20 per mille constrain (rows of the publisher's kind and form). WHAT STILL STOPS THE SENTENCE: (b) `mail` gives a hearer no delivery that names an address of this pack; (c) no test installs `delivery-policy` | `a_send_of_the_real_channels_pack_goes_out_under_the_address_this_pack_selects_one_delivery_lands_and_is_heard_as_one_signal_and_a_frame_naming_another_place_is_refused`, `deliveries_heard_from_channels_are_written_as_signals_once_each_and_with_the_default_marks_an_address_whose_bounces_pass_20_per_mille_is_constrained` (`heard.rs`); by the telling way: `signals_are_noted_only_by_the_addresss_own_provider_and_with_the_default_marks_an_address_whose_bounces_pass_20_per_mille_is_constrained_and_a_sender_reads_that_standing` |
| 7 | a Member with no `identity.read` at the place lists no address and reads no signal; `identity.none_fits` and no other face | PASSED, in another place and in the SAME place | `a_member_who_holds_no_identity_read_at_the_place_lists_no_address_and_reads_no_signal_in_another_place_and_in_the_same_place_and_with_no_fitting_address_select_answers_identity_none_fits_and_no_other_face` |
| 8 | an erase of a thread removes its passport; an erase of an address after its hold removes its signals | PASSED (decoded rows, raw keys and a scan of every stored row; the thread is a note, not a channel's) | `an_erase_of_a_thread_removes_its_passport_and_an_erase_of_an_address_after_its_hold_removes_its_signals_with_the_packs_body_switched_off` |
| 9 | the losses: the login is in no row, body or receipt and a send under the owner's own name asks by default; a priced request holds the provider's quote and gives it back on a refusal | NOT PASSED: G18, G172, G73 | what holds: a row holds the HANDLE of a login, never a value; a priced provider is asked nothing (`a_provider_that_names_a_price_before_or_after_the_reservation_is_asked_to_make_nothing_and_the_refusal_names_the_need`); `an_agents_request_reserves_nothing_and_asks_no_provider_before_the_owners_yes_and_one_make_is_asked_and_today_he_is_asked_again_for_the_reservation_and_the_make` |

Sentence 6, as it stands. THE HEARING WAY IS BUILT for `channels`: the pack lists `channels.delivery` in what it
hears, and its entry `identity.heard` writes one signal for each delivery row that proves one (the section "What the
run after the hearing landed changed"). The sentence does not pass yet, and nothing of the core stops it:
(a) IS MENDED: the real `channels.send` asks `identity.select` with a frame that names the thread's own place and
with arguments of two fields; this pack reads both now, and a delivery of the real send is heard (the section
"What the run that reads channels' select changed"). (b) `mail` offers a hearer
`mail.message` and `mail.message_state`; the state of a send is a row of `mail.outgoing`, which is told to no
hearer and names a mail account, not an address of this pack. (c) The standing is read with `identity.read`; no
test installs `delivery-policy` beside this pack. The telling way (a provider's own act fills
`identity.provider.signal_told`) stays as it was; CHID-N2 is not needed for the hearing way.

The four every pack owes: installed and used with no step by hand (every test: install, call, tick; one test has the
Owner give three powers to an agent with the core's `grant.give`); close, reopen and tick with the same result once
(sentence 4, and the reference's test); a second reader who must not see (sentence 7: no power here, the power
elsewhere, and a second member of the same place); an erase with the body switched off (sentence 8).

## What the mend run changed, and the door of each change

- RESERVE, THEN MAKE. `identity.request` writes nothing itself: it calls `identity.reserve` and then
  `identity.make`, two verbs of this pack, each an act of its own that is committed before the next begins. The
  reservation is the row `requested` with its make's key, put through Memory's own put; the make asks the one
  `provision` from that committed row and writes that it was asked whatever the provider answers. An answer that
  does not read, or a reference over the ceiling, ends no act: the outcome is looked up through `prove`. Doors:
  `a_provider_that_answers_unreadably_after_it_made_the_address_leaves_the_reserved_row_with_its_make_asked_and_is_asked_to_make_no_second_time`,
  and every test of a request (the Owner's request still answers `provisioned` in one call).
- THE ID of an address of the vault's own is `own_address_id(speaks_for, key)`: who it speaks for and the key of
  the request, never its text. It is the id of one giving of the address. The key a provider is asked under is
  `make_key(identity, key)`: no two addresses share one. A bound account keeps `address_id(platform, text)`.
- THE TEXT has one holder all the same: every row of a text is read at a claim (`claim` in `body/address.rs`),
  whatever its key and its place. A hold stands across every change of binding: a held-back address of the
  vault's own is bound by nobody as an account, and its last holder takes it again only as the same giving (the
  same row, the same shape, the same provider, a new make). A row that still holds its address keeps its holder,
  text, shape and provider at every put (the old "assignment, custody and binding are immutable"). A row of the
  text outside the act's place answers one word, `identity.address_taken`, before anything else is read. Doors:
  sentence 5's test and
  `a_request_for_an_address_whose_row_stands_at_another_place_live_or_held_back_is_refused_with_one_word_before_a_make_is_asked_and_at_its_own_place_the_last_holder_is_given_it_again`.
- THE ERASE FENCE. A row by the text (`identity.address_text`: the text's fingerprint as its key, the address's id
  as its body, no word) is written from the address's row once the address is really HELD (provisioned, or bound).
  An erase of the address takes it and both keys stay shut. Before any provider is asked, a reservation, a make
  and a binding ask Memory for a put at that key and throw the batch away: a shut key refuses them. So the same
  reservation played again, a fresh request under a new key and a binding of the text of an erased address are
  refused before any provider hears of it; a reservation that was never made writes no such row, and its erase
  shuts nothing. Doors:
  `after_an_address_that_was_made_is_erased_the_same_reservation_played_again_and_a_fresh_request_or_binding_of_its_text_are_refused_by_memory_before_any_provider_is_asked`,
  `an_erase_of_a_withdrawn_reservation_does_not_shut_the_text_under_the_address_that_holds_it_now` (seen red
  twice on the way: Memory keeps a row's earlier source through a put again and through a delete).
- "CANNOT TELL" IS SHOWN. The row counts such answers (`reads`); the address is shown as `Unresolved`; the read
  is armed again while the count is under `identity.settle.reads` (default 10, a minute apart); a person's request
  for the address asks the read once more; no `provision` is ever asked again. Door:
  `a_make_the_provider_cannot_tell_of_is_shown_as_unresolved_its_read_is_armed_again_up_to_the_settings_bound_and_no_second_provision_is_asked`.
- "NOT MADE" TRAVELS. The row is written with `no_make`, never deleted; it holds nothing; a fresh request is a new
  row under a new key. Door, with a second machine that held the open row:
  `a_make_the_provider_tells_made_nothing_is_not_made_for_good_on_both_machines_and_a_fresh_request_is_a_new_row_under_a_new_key`.
- A RESERVATION IS WITHDRAWN, not left: `identity.withdraw` gives up a reservation whose make was never asked
  (its row says "not made", its text is free); a make that was asked is not withdrawn
  (`identity.make_unresolved`). It is the way back that `identity.reserve` declares. Door: `real_filler.rs` (the
  reservation the real filler refuses to make) and the unreadable-answer test.
- NO PRICED MAKE: a provider whose `describe` names a price or a currency is refused before a row is reserved
  and again before its `provision` is asked, so a price named after the reservation stops the make too
  (`identity.priced_make_has_no_hold`; the sentence names G73).
- A MEMBER READS THEIR OWN: `identity.read` (every address of the place) is in the admin's preset alone;
  `identity.read.own` answers only the addresses that speak for the person the act is for. No role notes a signal:
  `identity.signal.note` is the entry of `identity.provider.signal_told`, and only the own act of the address's
  provider is heard. Doors: sentence 7's and sentence 6's tests.
- RELEASE AND ROTATE. A release is refused while a make of the address is open (`identity.make_unresolved`), is
  declared one-way with its two losses, and refuses a hold set under zero. No operation of the port puts a new
  account behind an address, so `identity.rotate` and the word `identity.rotated` are gone: a new address is a
  request, the old one is released by an act of its own, and old threads keep the old address. Doors:
  `a_new_address_for_the_same_agent_is_a_separate_address_old_threads_keep_the_old_one_and_a_release_is_refused_while_a_make_is_open`,
  `a_release_under_a_hold_set_under_zero_is_refused_and_the_address_stays_live`.
- A PASSPORT PINS A GIVING: the address row and the passport carry `assignment` (for an address of the vault's
  own its id; for an account the id of the act that bound it). A select on a passport whose address was given to
  another answers `identity.none_fits`; a pin does not take it over; the owner's change writes it anew. Door:
  `after_an_account_is_unbound_and_bound_by_another_person_the_old_passport_chooses_nothing_until_the_owners_change`.
- THE REAL FILLER: `real_filler.rs` asks the mailbox provider's pack once through the base host: a request that
  names the domain alone reserves `mail-` and 32 hex digits of the id at that domain, byte for byte the filler's
  own derivation, and the filler refuses a named address. The make is not reached there (the filler's need G19).
- A RULE ROW THAT NAMES ONE ADDRESS names it by its text; `identity.select` finds the caller's address that holds
  that text (a live one first), since an address of the vault's own has no id made from its text. Door: the
  named row in the new-address test (seen red once with the old resolution: `identity.none_fits`).
- Smaller: a select with no passport and no relationship named answers `identity.none_fits` (no "one live face");
  an answer of the port is read in its exact form; the job's verb is refused a call by hand; an address that is
  not made yet is routed nothing; the hex of a thread's key is the core's.
- Kept from the runs before: `an_address_of_the_vaults_own_for_anyone_who_is_not_an_agent_of_the_vault_is_refused_before_a_row_is_reserved_or_a_make_asked`,
  `today_an_armed_job_that_arms_itself_again_for_the_very_moment_it_was_due_at_is_not_fired_again` (CHID-N3),
  `a_make_the_provider_tells_was_made_is_looked_up_through_prove_at_once_and_only_its_answer_settles_the_row`,
  `a_make_told_by_a_pack_that_does_not_provide_the_address_is_refused_and_the_requested_address_stands`.

## What the second mend run changed, and the door of each change

- A MAKE IS OPENED BEFORE ITS PROVISION. `identity.request` is three acts of this pack inside it, each committed
  before the next: `identity.reserve`, `identity.make.open` (the row says that its make is asked: the field
  `make_opened`), `identity.make`. The make asks no provider for a row whose make was not opened
  (`identity.no_such_step`, which names the verb). So no `provision` is out for a row that says "never asked",
  and a withdraw that commits between a provision's own commit and the make's batch meets an opened row. Before,
  that withdraw freed the row and its text while the provider kept the account, and nothing released it.
- A WITHDRAW FREES NOTHING ON THIS MACHINE'S BELIEF. `identity.withdraw` of a row whose make was opened or asked
  asks the provider's `prove`: "not held" (the make never left) writes "not made" and frees the text; "held"
  makes the row provisioned, then bound, and it is given back as an account is (`identity.release`); no proof:
  refused with `identity.make_unresolved`, and the row stands with its make's key. A reservation whose make was
  never opened is withdrawn as before. The provider's telling (`make_told`) and the job `identity.settle` hear a
  make that was opened and never written as asked, too. Doors (`tests/identity/open_make.rs`):
  `a_withdraw_between_the_provisions_own_commit_and_the_makes_batch_frees_nothing_the_row_still_knows_the_account_and_the_request_asked_again_binds_that_one_account`
  (run red with the mend switched off: the withdraw was done and freed the text) and
  `a_withdraw_of_a_reservation_whose_make_was_opened_is_settled_by_prove_not_held_frees_the_text_and_held_keeps_the_account_under_its_row`.
  The provider's telling of such a make:
  `a_providers_telling_that_it_made_nothing_is_heard_for_a_make_that_was_opened_and_never_written_as_asked_and_the_row_says_not_made`
  (run red with that change switched off: the row stayed requested).
  The moment "the provision is committed, the make's batch is not" cannot be made through `identity.make` on one
  machine: the test makes it with a door of the test provider that commits what its `provision` commits.
- ONE RESERVATION FOR THE USUAL REQUEST. A request that names the domain alone derives its local part from a new
  id, so a second one, asked while the first make was unresolved, reserved and made a second mailbox. The same
  person's reservation for that platform, shape, provider and domain whose make is still open is now answered
  instead, and its read is asked once more past the bound. Door (run red with the mend switched off: a second id):
  `the_usual_request_asked_twice_by_the_same_caller_while_the_first_is_unresolved_is_one_reservation_and_one_make_at_the_provider`.
  A live address at the domain does not stop a new request: a second address for one agent is asked as before.
- AN INNER RESERVE WHOSE ANSWER IS NOT AT HAND names the row it wrote by its make key (a fresh row, or the last
  holder's old row taken again), not always the fresh id. No door of its own: the base host gives no way to lose
  an inner act's answer in a test.
- THE TEST PROVIDER'S RELEASE answers as the real filler's (it closes no account); and ONE DOOR OF SENTENCE 4
  runs against the real filler:
  `the_usual_request_against_the_real_filler_reserves_one_row_opens_its_make_and_stops_at_the_fillers_first_read_of_its_server_and_asked_again_it_reserves_no_second_row`.

## What the run after the hearing landed changed, and the door of each change

- THE ENTRY THAT HEARS. `d.hears = [channels.delivery]`, one job `JobDecl::hearing(identity.heard)` under the power
  of that name (in the Grant the pack asks), and the verb as a write of class standing-grant work that only the
  core calls; the body runs it only as the pack's own act. For each change of that kind it reads the row through
  its own act's view in the publisher's form (`src/heard.rs`: the form of `channels`, from `forms-channels`, read
  whole by the strict reader) and writes one `identity.signal` row at the ADDRESS'S place, under the key of the
  address, the sort and the delivery row: told again, or the row put again in the same state, it is the same row.
  A row that is gone, does not read, or names an id no address row stands under writes nothing.
- WHAT A STATE PROVES (`heard::signal_of`). `Delivered`: a delivery. `Failed`: a bounce, but not with the reason
  `not_there` (the service holds nothing under the send's key: nothing was sent). `Sending`, `Unknown`, `Held`,
  `Cancelled`, `Suppressed`: nothing yet. `// CHOICE[chid-heard-failed]`: `channels` publishes one failed state
  and a one-word reason; the old code counted a mail service's bounce. A row heard as leaving and heard again as
  delivered is one signal, written at the change.
- THE ENTRY READS AT THE VAULT'S LEVEL. The first door was red on this: the pack's other reads cut an address to
  the call's place, and the entry that hears runs at the vault's own place, where an address of a world is "not
  there". The entry reads the address row by its key, wherever it stands. No other entry runs at the vault's
  level (`identity.settle` runs at its row's place; the two fills run at the caller's).
- THE DOORS (`tests/identity/heard.rs`). (1) The channels pack's REAL declaration (the kind, its reader rule)
  with a body of the tests' own whose `channels.send` writes the delivery row in the publisher's own form, from
  its turn and its thread as the real send does: 24 deliveries and 1 bounce are heard once each, the address is
  `Constrained` (40 per mille), a leaving row and a `not_there` row write nothing, and the Owner's own call of `identity.heard` is refused. It also proves that this
  pack's second spelling of the form reads the publisher's bytes. NOT the real send: see (2). (2) Then a pin of
  that day's truth (the real send was refused `channels.no_identity`); the next run turned it round into the door
  of the real send (the section "What the run that reads channels' select changed"). The tests' own body stays for
  door (1): the test platform answers no bounce by its reason, and 25 real sends are 25 set-ups of a turn.
  NOT RUN against the tree before the core's landing (no other commit may be checked out here): before it a
  hearer was told no such row at all; the core's own door is `a_card_read_by_the_readers_of_its_sources_is_told_to_a_hearer_that_may_read_it`.
- ONE SEND, ONE SIGNAL, BY BOTH WAYS. A provider that tells a signal about a send of `channels` names the
  `channels.delivery` row as `about`: the told signal and the heard one are then the same row. A provider that
  names another row counts the send twice. No landed filler tells a delivery today.
- AFTER AN ERASE OF A THREAD OR A TURN the delivery row goes (its sources) and the signal STAYS with the address:
  a sort, a moment, and a key made of the fingerprint of the delivery row's key (itself fingerprints and an act's
  id). No word, no address of a contact, no id of the conversation. It goes with the address (sentence 8).
- READ ONLY, FOR THE PACK OF PHONE LINES: an erase of an `identity.address` row is still told to NO other pack
  that hears that kind. The kind declares no reader rule, and the core gives another pack's plain row to a hearer
  only of a kind read by anyone in the place or by the readers of its sources (`core-gate-read`, `view.rs`,
  "a kind with any other rule, or with none, is another pack's alone"); an erase is told only of a row the
  hearer was told of. Nothing was built for it.
- The seconds: `cargo check -p pack-channel-identity` after a one-line edit: 0.49 s (load about 17); the tests, built and run by
  `tools/test_change.py`: 11.2 s at load 18 (the one binary of `tests/identity/` runs in 3.1 s under `cargo test`; 74 tests: 39 pure, 35 through the base host).

## What the run that reads channels' select changed, and the door of each change

The second reading's line: beside this pack the real `channels.send` was refused `channels.no_identity`, because
`identity.select` refused its call twice over. The ruling: this pack reads what the landed channels pack sends.

- THE FRAME. `identity.select` is declared `PlaceFrom::Input`: its act is judged at the place its frame names. The
  body refuses `pack.input_frame` when that place is not the place the thread's row sits at, as the act's view
  gives the row; a thread the act is not shown is refused the same way (its place cannot be read, and the refusal
  does not say which of the two it was). A caller chooses no other place. A frame that names no place is refused
  by the frame's own reader.
- THE ARGUMENTS. `SelectArgs` is read whole, or with its LAST field left out as `relationship: None` (`select_args`
  in `src/body/mod.rs`: on an unexpected end one zero byte is added, and the bytes must then read exactly). Bytes
  cut anywhere else, and bytes with anything after the last field, do not read (`identity.unreadable`). The form
  itself is unchanged, and so is every form of the port.
- WITH NO RELATIONSHIP NAMED the answer comes from the thread's passport alone, as before: the doors pin the thread.
- THE TESTS' OWN CALLS of `identity.select` go through `call` and `refusal` of `tests/identity/harness.rs`: for this
  one verb their frame now names home, where the tests' threads (notes) sit. No assertion of theirs changed.
- DOORS (`tests/identity/heard.rs`, the real channels pack and its own test platform beside this pack):
  `a_send_of_the_real_channels_pack_goes_out_under_the_address_this_pack_selects_one_delivery_lands_and_is_heard_as_one_signal_and_a_frame_naming_another_place_is_refused`
  (red without the change: the first select is refused `pack.input_frame`, "it names a place, and the verb acts at
  the call's place"): the two-field bytes in a frame naming the thread's place answer the passport's address; the
  same bytes in a frame naming another place are refused, called at home and called at that place; bytes with a
  byte past the last field are refused; the real send is done, one delivery row stands, one signal is written,
  told once. And
  `after_the_rule_row_is_changed_a_send_of_the_real_channels_pack_on_the_same_thread_goes_under_the_passports_address`:
  the Owner binds a second account and changes the rule row to name it; a select with a relationship on a thread
  with no passport answers the second account (the row is in force); a send on the pinned thread is heard as a
  signal of the FIRST account (two signals there, none on the second).

## The old code, piece by piece (lines at the old repository's commit the brief names)

| piece | mark | old lines | here |
|---|---|---|---|
| the address and its two lives (`channel_identity/record.rs`, `lifecycle.rs`, `transition.rs`, `binding.rs`, `auth_mode.rs`, `channel_identity_shape.rs`) | PORT | 1,544 | `address_life.rs`, `address_form.rs` (529 code), called by `body/address.rs` |
| an address is given once: the assignment and the hold (`channel_identity/assignment.rs`, `assignment/`) | PORT | 946 | `assignment.rs` (132), `claim` and `put_address` in `body/address.rs` |
| which address speaks here (`channel_identity_selection/selection_resolution.rs`, `thread_mask.rs`, `channel_identity/sender.rs`) | PORT | 731 | `selection.rs` (326), `body/select.rs` |
| the passport (`thread_passport/`, `thread_passport.rs`) | PORT | 926 | `passport.rs` (166; NOT CALLED by the body, see below), `pin` in `body/select.rs` |
| alias addresses (`channel_identity/alias.rs`) | PORT | 263 | `alias.rs` (107; NOT CALLED: the brief's declaration has no verb that adds an alias) |
| the declaration | REWRITE | 1,706 | `lib.rs`, `declaration.rs`, `forms.rs` (704) |
| the rule rows as a Setting | REWRITE | 691 | `rule_rows.rs` (94) |
| getting, binding, rotating, releasing | REWRITE | 3,458 | `body/address.rs`, `body/mod.rs` (619) |
| the standing from signals | REWRITE | 755 | `standing.rs` (77), `note_signal` and `standing` in the body |
| the ramp (`channel_identity_autonomy/`) | DROP | 4,991 | its invariant: a bound account records the mode of `identity.delegated.start_mode` (sentence 1's test) |
| the table of what each provider can do | DROP | 292 | its invariant: each provider answers `describe`, and what it names there is read before a row is reserved (`real_filler.rs`, the priced door) |

Rules of the old files that the port could not keep are in `PORTED.md` ("Rules of the old files not kept as they
were"). Kept in the body in this run: the mail adapter's check of a provision (the address is the row's own; the
binding is an agent's, by the shown row of the person or the act's proved writer).

## What stays after an erase, and why

- An erase of an address takes its row, its signals (`erased_with`) and, once it was made, its row by the text
  (written from it); an
  erase of a thread takes its passport (written from the thread's row). Proved by a scan of every stored row for
  the address's bytes, and by the raw keys.
- A passport names an address by its id and its giving. After the erase of that address the passport stays until
  its thread goes: it holds ids and a moment, no word. `identity.select` then answers `identity.none_fits` there.
- The keys of an erased address stay shut (the core's rule), the one by its text too: that text is not asked for
  or bound again in this vault. This is the old rule "an erased address stays marked, so that a replay cannot
  bring it back", and it is stricter than the old hold: it does not end with the hold.
- A write of this pack answers ids and states: no kept answer holds an address. The reads' answers are not kept.
- The provider's reference sits on the address's row and goes with it. It holds no secret (the port's rule).
- A row that says "not made" stays: it holds the text of an address that was never made, until it is erased.
- An address whose person or agent is erased STAYS: its row names that person by id and holds no word of them, and
  nothing here hears the erase of a person. The address then speaks for nobody. Releasing it at its provider on
  that erase is not built.

## What is NOT done, each with its reason

- TWO MACHINES, ONE MAKE (the lead's ruling A): a request on a second machine reserves AND makes there. A body
  cannot tell whether it runs on the home machine, and no act of the pack's own is started at home for a row that
  arrived (CHID-N7). Two machines that have not met and ask for one text each reserve a row (two ids) and each
  asks its provider once; after they meet both rows stand. NOT PASSED with CHID-N7.
- A TEXT THAT PASSED ON AFTER A HOLD'S END: the row by the text is then put again from the new holder's row, and
  Memory keeps the old address among its sources (CHID-N8). An erase of the OLD address then takes the row and
  shuts the text: the new address stands and speaks, but after a release its holder cannot take it again, and
  nobody is given that text again. Safe, and too strict.
- An agent's `identity.request` is asked FOUR times today for one make (the send; the reservation; the opening
  of the make; the make): CHID-N6, one more than before the second mend run, because the opening is an act of its
  own. An agent that calls `identity.reserve`, `identity.make.open` and `identity.make` itself is asked three times.
- Two acts of `identity.make` for one reserved row in one moment each ask `provision` under the row's one make
  key before either writes that it was asked (the second act's batch is then refused by the Store): the port's
  rule "provision once under a key" is what keeps that to one make, as before this run.
- A reserved row whose make was OPENED and then REFUSED outright by its provider (the real filler's "name not
  derived", a filler switched off, the Gate's refusal of the filler's read of its server) stays reserved with its
  make open. A refusal of a fill is no proof that nothing left under the key, so `identity.withdraw` asks `prove`,
  and the real filler's `prove` proves nothing without a reference of its own and never says "not held": against
  it such a row is given up by nobody (the same request asked again is answered that row and asks the make again
  under the same key). What would end it: a filler whose `prove` or `make_told` says "not held" for a key it never
  took. This is stricter than before the second mend run (a line for the lead).
- "An agent" is read from the field words of `people.person` that this body spells itself (`kind`, `standing`,
  `agent`, `in`): a typed reader is asked of the core (CHID-N9); one test breaks if a word is renamed.
- A PROVISION THAT IS ITSELF HELD, AND A WITHDRAW MEANWHILE (not mended, no door for it): when the filler's
  `provision` waits on an ask of its own after the make was opened, nothing has left yet; a provider whose `prove`
  can say "not held" then lets a withdraw free the row, and the held `provision` can still go out when its ask is
  answered: an account that no row knows. The real filler and the test provider's usual modes never say "not
  held", so there the withdraw is refused. The mend that fits: the `provision` is bound to the row's version when
  it is admitted, so a held one does not leave over a row that changed (the core binds a send to people that way).
- THE TEST PROVIDER STILL TAKES ANY NAME: the real filler refuses a local part that is not the derived one. 67
  places of the tests name an address whole; they were not turned in the minutes of the second mend run.
- Hearing the deliveries of `mail` (sentence 6): above.
- THE FIRST PASSPORT OF A THREAD A SEND STARTS: the landed `channels.send` names no relationship and writes no
  passport, so on a thread with no passport `identity.select` answers `identity.none_fits` and the send ends
  `channels.no_identity`. Who writes the first passport (the sender calls `identity.pin`, or a selection with no
  relationship named picks by a rule) is the two packs' names: not changed in the run that reads channels' select.
- The port's `signals` operation is called by no code. It is not withdrawn: the landed filler declares its entry.
- The provider's own telling of a make (`make_told`) is called by the test provider only: the mailbox provider's
  outcome entry does not call it yet (its own gap), so against it a make is settled by `prove` alone.
- `Described` cannot say that a provider derives the local part: the caller must know to name the domain alone.
- Custody of a login (G18): `identity.bind` records the handle the caller hands in; nothing proves it stands in the
  keystore, a bound account is selectable on the handle alone, and `identity.unbind` drops the handle only.
- "May speak as this address" as a Grant at the address's row (G20).
- "An address of the vault's own is an agent's": a caller whose view does not give the agent's row of
  `people.person` cannot ask for an address for that agent. No door tries an admin who is not shown the row.
- Money (G73, G105): nothing is held on any line; a priced provider is refused.
- The passport's evidence (the message's own id, the first pin's evidence, a winner by evidence on two machines)
  and the rules of `passport.rs`: the passport is one row per thread keyed by the thread's row key, any row the
  caller is shown can be the thread, and the later-stamped row wins when two machines meet. `passport.rs` is
  ported and tested, and no body calls it. It waits for a pack that sends.
- Alias addresses: `alias.rs` is ported and tested; no verb adds or removes an alias, no row holds one.
- A retiring predecessor's inbound: an unbound account ends at once and the route read names no predecessor.
- The scopes of a rule row and the precedence over places: `identity.select` hands the rules no scope; the nearest
  PLACE's value of `identity.select.rules` wins by Setting's own rule, and two rules for one relationship are
  refused before a priority can choose.
- A facet's id is taken from the caller as handed (the persona pack's kind is not published to check it against).
- Signals are plain rows of a table, not records of Memory's; the standing is counted from all of them at each
  read and at each telling. A count kept beside the rows is not built: on two machines it would drift from the
  rows it counts (the same rows must give the same state); a paged read under a ceiling is the next step.
- The home address inside the vault (the old `own_app` handle, born live): not built.

## The test provider (`tests/identity/harness.rs`), and what it answers as

A small pack `mailboxes` that fills `identity.provider`. Its shapes are read from the names page of the mailbox
provider's pack (the one filler that is built): the make is a send with no way back
(`checkin.class.outbound_send`, `OneWay`); `provision` answers `Held { login, reference }` or `Unknown { reference }`
and, under a key it holds a row for, makes nothing again; `prove` answers `Held` only when it is handed its own
reference back, else `CannotTell`, and `NotHeld` in ONE mode only (for a key it holds no row of; the real filler
never says it); `release` is a read entry that refuses with `identity.not_offered`, as the real filler's, unless a
test opens a provider that closes accounts (`open_releasing`: three doors of what a release hands over); in other
modes it names a price, never tells, or answers bytes that are not the port's form. A plain verb of its own,
`mailboxes.provision_committed`, commits what its `provision` commits: a fill is reached by no call by hand. Its
own jobs tell what became of a make and the signals it was shown. It counts every call of its make (`attempts`)
beside its makes. It differs from the real filler in three things, said here: it takes the name it is asked for
(the real one makes only the derived local part: `real_filler.rs`), its reference is derived from the request's key
(the real one names a server and an account), and it gives a login's handle (the real one gives none).

## The names other packs lean on

Verbs: `identity.select` (ITS FRAME NAMES THE PLACE THE THREAD'S ROW SITS AT, `ActInput { place: Some(..) }`: no place or
another place is refused `pack.input_frame`; its arguments may leave the last field `relationship` out, read as
none, and then only the thread's passport answers), `identity.pin`, `identity.repin`, `identity.bind`, `identity.unbind`, `identity.request`
(with `identity.reserve`, `identity.make.open` and `identity.make` inside it), `identity.withdraw`, `identity.release`, `identity.read` and
`identity.read.own` (the standing a sender reads: `ReadArgs::Address`, field `standing`). The job
`identity.settle`; the entry that hears, `identity.heard` (only the core calls it). It HEARS `channels.delivery`
(the publisher's form, from `forms-channels`). Kinds: `identity.address`, `identity.address_text`, `identity.passport`, `identity.signal`.
Keys: `identity.select.rules`, `identity.release.hold` (risky), `identity.delegated.start_mode` (risky),
`identity.standing.marks`, `identity.standing.warmup`, `identity.settle.after_ms`, `identity.settle.reads`. The port
`identity.provider`: `describe`, `provision`, `prove`, `release`, `signals`, filled by the pack that provides a kind
of address; `make_told` and `signal_told`, filled by this pack and CALLED by a provider from an act of its own.
WHERE THE FORMS STAND: a form another pack sends or reads, and the name of a kind, is written once, in the crate
`forms-channel-identity`; this pack is its publisher and names it by its own path (`forms::AddressSeen`,
`kinds::ADDRESS`). A field or a case is added THERE, at the end; the bytes from before stay in its `kept_bytes.tsv`.
The other forms are in `src/forms.rs`, postcard, fields in the order written; the provider's reference is the last field
of `Provisioned::Held`, `Provisioned::Unknown`, `Proved::Held`, `ProveRequest` and `ReleaseRequest`, always
written, and an answer is read in that exact form. Ids: `address_id(platform, address)` for a bound account,
`own_address_id(speaks_for, key)` for an address of the vault's own, `make_key(identity, key)` for a make,
`derived_local_part(identity)` for a provider that derives the local part.

Choices: `// CHOICE[chid-passport-row]` (the passport is a row of a table read by the thread's readers, not a
Claim: a thread is another pack's row, and one key per thread is what makes "one passport" hold);
`identity.settle` is an armed job, not a verb the Gate calls with an outcome (`// CHOICE[chid-settle]`).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: An address of the vault's own is refused for anyone who is not an agent of the vault in standing. Guard: `tests/identity/main.rs::gate::an_address_of_the_vaults_own_for_a_human_is_refused_before_a_row_is_reserved_or_a_make_asked`. Break: in `src/body/address.rs`, `check_an_agents`, `person.kind == PERSON && fact("kind") == Some("agent") && fact("standing") == Some("in")` becomes `person.kind == PERSON && fact("standing") == Some("in")`.

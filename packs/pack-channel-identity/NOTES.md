# identity (`pack-channel-identity`): notes of the builder

Which outside address or number speaks for whom: how someone of the vault comes to hold one, which one stands on a
thread, how a binding ends. Three runs made it: the pure rules ported ahead (`PORTED.md`), a first body with its gate
tests (cut short), and this run (the merge of the core's later landings, the port's forms the fillers asked for, the
offerer's checks, the notes).

## The three numbers (on the builders' machine, load about 20 on 30 threads)

- Lines of Rust: 2,910 code (with doc comments) in 14 files, 1,577 tests (454 beside the ported modules, 1,123 in
  `src/tests.rs` and `tests/identity/`). The old code it stands for: 11,020 lines, tests apart (table below).
- `cargo check -p pack-channel-identity` after a one-line edit: 0.37 s, 0.42 s, 0.53 s. Its tests after a one-line
  edit, built and run: 2.9 s and 3.0 s (58 tests: 38 pure, 20 through the base host).
- No outside crate.

## The gate, sentence by sentence

| # | the sentence | state | the test (`tests/identity/`), or the need |
|---|---|---|---|
| 1 | a person binds an account they have; select gives it by a rule row; the passport is written at the first send; the send asks; no rotate, no hold; unbind takes the login out of custody | NOT PASSED: G18 (custody), G172 (the send's ask) | what holds: `a_person_binds_an_account_they_have_select_gives_it_by_a_rule_row_the_first_send_writes_the_passport_and_it_is_never_rotated_or_held_back` (the row records the start mode and drops the login's handle at the unbind; no keystore is touched) |
| 2 | after the rule row is changed a send on the same thread goes under the old mask; two machines leave one passport | PASSED | `after_the_rule_row_is_changed_a_send_on_the_same_thread_still_goes_under_the_old_mask`, `two_machines_that_send_first_on_one_thread_with_two_addresses_leave_one_passport` |
| 3 | a send by someone whose Grant does not name the address is refused by the Gate before any filler is called | NOT PASSED: G20 | what holds: `an_address_that_speaks_for_another_person_is_never_selected_for_a_caller_and_an_address_has_one_holder` |
| 4 | one request at the provider; requested, provisioned on the outcome, bound; an unknown outcome is looked up through `prove`; asked once after a close, a reopen and a tick | PASSED | `a_request_makes_one_request_at_the_provider_the_address_is_requested_then_provisioned_on_the_outcome_then_bound_an_unknown_outcome_is_looked_up_through_prove_and_after_a_close_a_reopen_and_a_tick_the_provider_was_asked_once`; also `while_a_make_is_open_under_a_key_a_second_request_makes_no_second_provision_and_prove_is_asked_at_once` and `what_provision_answered_is_what_prove_and_release_are_handed_byte_for_byte_after_a_close_and_a_reopen` |
| 5 | a released address is held back; another agent's request inside the hold answers `identity.held_back`; what arrives is routed; an agent cannot shorten the hold, the Owner can, the change is listed | PASSED | `a_released_address_of_the_vaults_own_is_held_back_a_request_for_it_for_another_agent_inside_the_hold_answers_identity_held_back_what_arrives_is_still_routed_an_agent_cannot_shorten_the_hold_the_owner_can_and_the_change_is_in_the_list_of_changes`; a provider with no release: `a_release_the_provider_does_not_offer_holds_the_address_back_here_and_neither_the_row_nor_the_receipt_says_the_provider_gave_it_back` |
| 6 | deliveries heard from `channels` and `mail` are written as signals; bounces over 20 per mille constrain; `delivery-policy` reads that standing | NOT PASSED: CHID-N4, CHID-N2 (the hearing is not built) | what holds: `signals_noted_for_an_address_are_rows_and_with_the_default_marks_an_address_whose_bounces_pass_20_per_mille_is_constrained_and_a_sender_reads_that_standing` |
| 7 | a Member with no `identity.read` at the place lists no address and reads no signal; `identity.none_fits` and no other face | PASSED | `a_member_who_holds_no_identity_read_at_the_place_lists_no_address_and_reads_no_signal_and_with_no_fitting_address_select_answers_identity_none_fits_and_no_other_face` |
| 8 | an erase of a thread removes its passport; an erase of an address after its hold removes its signals | PASSED | `an_erase_of_a_thread_removes_its_passport_and_an_erase_of_an_address_after_its_hold_removes_its_signals_with_the_packs_body_switched_off` |
| 9 | the losses: the login is in no row, body or receipt and a send under the owner's own name asks by default; a priced request holds the provider's quote and gives it back on a refusal | NOT PASSED: G18, G172, G73 (the money half is not built) | what holds: a row holds the HANDLE of a login (an id), never a value; `identity.request` is a send with no way back, so `an_agents_request_waits_for_the_owner_and_his_one_yes_makes_one_request_at_the_provider` |

Sentence 6, why. `channels.delivery` is a plain table read by the readers of its source: the core tells a hearer a
row of Memory's shapes or a table read by anyone in the place, so a hearer is never told it (CHID-N4), and `channels`
is not in this tree yet. `mail` offers a hearer `mail.message` and `mail.message_state`; the state of a send is a row
of `mail.outgoing`, which is told to no hearer, and it names a mail account, not an address of this pack. The other
way, a platform's own act that calls `identity.signal.note`, is held for an ask (CHID-N2). The last clause: the
standing is read with `identity.read`; no test here installs `delivery-policy` beside this pack.

The four every pack owes: installed and used with no step by hand (every test: install, call, tick; two tests have
the Owner give one power to an agent with the core's `grant.give`); close, reopen and tick with the same result once
(sentence 4, and the reference's test); a second reader who must not see (sentence 7: no power here, the power
elsewhere); an erase with the body switched off (sentence 8, by a scan of every stored row).

## Doors added in this run, beside the gate

- `an_address_of_the_vaults_own_for_anyone_who_is_not_an_agent_of_the_vault_is_refused_before_any_filler_is_called`:
  the old rule of the mail provider's adapter, kept once at the offerer. The proof is the row `people.person` of the
  one the address would speak for, as the act is shown it (the kind agent, standing in), or the act's own proved
  writer for an agent who asks for itself. The Owner himself, another human and an id that is nobody's are refused.
- `today_an_armed_job_that_arms_itself_again_for_the_very_moment_it_was_due_at_is_not_fired_again`: TODAY'S TRUTH of
  the core (need CHID-N3), tried with a small test pack: a firing exactly at its due moment that arms the job again
  for that moment is not fired again; a firing that came late fires again. `identity.settle` arms itself ONE
  MILLISECOND after its firing's own moment because of this fault and for no other reason (the comment at the
  place names CHID-N3). When the core mends it, this test turns round and the millisecond goes.
- `a_make_the_provider_tells_made_nothing_ends_the_requested_address_and_only_the_providers_own_act_is_heard`: the
  provider's own job fills `identity.provider.make_told`; nobody is asked; the Owner's own call of the entry is
  refused by the Gate (`gate.no_such_verb`: an entry only the core calls).
- `a_make_the_provider_tells_was_made_is_looked_up_through_prove_at_once_and_only_its_answer_settles_the_row`: "made"
  is a word; the provider's `prove` is asked at once and its answer settles the row.
- `a_make_told_by_a_pack_that_does_not_provide_the_address_is_refused_and_the_requested_address_stands`: a second
  test pack (`meddler`) is handed the right key and tells from its own job; the body hears only the own act of the
  pack that provides the address (`cx.is_own_act_of(provider)`). Tried once with that check taken out: the test
  fails, so it proves the check.
- `a_rotate_the_provider_does_not_offer_is_refused_before_any_request_leaves_and_one_it_offers_makes_one_request`: the
  invariant of the dropped table of what each provider can do.
- `a_request_for_an_address_whose_row_stands_at_another_place_is_refused_before_any_filler_is_called_and_at_its_own_place_the_last_holder_is_given_it_again`:
  an act writes only inside its place, so a request that could not write the row asks no provider; and the way back
  that `identity.release` declares (a request by the last holder inside the hold) is true. Tried once with the
  check taken out: the provider was reached before the Gate refused the act.

## The old code, piece by piece (lines at the old repository's commit the brief names)

| piece | mark | old lines | here |
|---|---|---|---|
| the address and its two lives (`channel_identity/record.rs`, `lifecycle.rs`, `transition.rs`, `binding.rs`, `auth_mode.rs`, `channel_identity_shape.rs`) | PORT | 1,544 | `address_life.rs`, `address_form.rs` (529 code), called by `body/address.rs` |
| an address is given once: the assignment and the hold (`channel_identity/assignment.rs`, `assignment/`) | PORT | 946 | `assignment.rs` (132), `check_free` in `body/address.rs` |
| which address speaks here (`channel_identity_selection/selection_resolution.rs`, `thread_mask.rs`, `channel_identity/sender.rs`) | PORT | 731 | `selection.rs` (326), `body/select.rs` |
| the passport (`thread_passport/`, `thread_passport.rs`) | PORT | 926 | `passport.rs` (166; NOT CALLED by the body, see below), `pin` in `body/select.rs` |
| alias addresses (`channel_identity/alias.rs`) | PORT | 263 | `alias.rs` (107; NOT CALLED: the brief's declaration has no verb that adds an alias) |
| the declaration | REWRITE | 1,706 | `lib.rs`, `declaration.rs`, `forms.rs` (704) |
| the rule rows as a Setting | REWRITE | 691 | `rule_rows.rs` (94) |
| getting, binding, rotating, releasing | REWRITE | 3,458 | `body/address.rs`, `body/mod.rs` (619) |
| the standing from signals | REWRITE | 755 | `standing.rs` (77), `note_signal` and `standing` in the body |
| the ramp (`channel_identity_autonomy/`) | DROP | 4,991 | its invariant: a bound account records the mode of `identity.delegated.start_mode` (sentence 1's test) |
| the table of what each provider can do | DROP | 292 | its invariant: the rotate test above |

Rules of the old files that the port could not keep are in `PORTED.md` ("Rules of the old files not kept as they
were"). Kept in the body in this run: the mail adapter's check of a provision (the address is the row's own; the
binding is an agent's, by the shown row of the person or the act's proved writer).

## What stays after an erase, and why

- An erase of an address takes its row and its signals (`erased_with`); an erase of a thread takes its passport (the
  passport is written from the thread's row). Proved by a scan of every stored row for the address's bytes.
- A passport names an address by its id. After the erase of that address the passport stays until its thread goes:
  it holds two ids and a moment, no word. `identity.select` then answers `identity.none_fits` on that thread.
- The key of an erased address stays shut (the core's rule): that address is not asked for again in this vault.
  This is the old rule "an erased address stays marked, so that a replay cannot bring it back".
- A write of this pack answers ids and states: no kept answer holds an address. `identity.select` and
  `identity.read` are reads; their answers are not kept.
- The provider's reference sits on the address's row and goes with it. It holds no secret (the port's rule).
- An address whose person or agent is erased STAYS: its row names that person by id and holds no word of them, and
  nothing here hears the erase of a person. The address then speaks for nobody: `identity.select` gives it to no
  caller. Releasing it at its provider on that erase is not built.

## What is NOT done, each with its reason

- Hearing the deliveries of `channels` and `mail` (sentence 6): above.
- The port's `signals` operation is called by no code.
- Custody of a login (G18): `identity.bind` records the handle the caller hands in; nothing proves it stands in the
  keystore, and `identity.unbind` drops the handle from the row only.
- "May speak as this address" as a Grant at the address's row (G20): `identity.select` gives an address only to the
  person it speaks for, and `identity.pin` takes only the sender's own address.
- "An address of the vault's own is an agent's": a caller whose view does not give the agent's row of
  `people.person` cannot ask for an address for that agent (`identity.not_an_agents`: a person not shown reads as
  not there). The Owner is shown it; an agent asks for itself. No door tries an admin who is not shown the row.
- Money: `describe` answers a price; `identity.request` holds nothing on any line (G73, G105).
- The passport's key for mail ("passports stay on the message's own id") and the rules of `passport.rs` (the sticky
  mask over observed claims): the passport here is one row per thread, keyed by the thread's row key, and the
  second writer's stale batch is refused by the Store. `passport.rs` is ported and tested, and no body calls it.
- Alias addresses: `alias.rs` is ported and tested; no verb adds or removes an alias, no row holds one.
- The scopes of a rule row (relationship, brief, space, world): `identity.select` hands the rules no scope; the
  nearest PLACE's value of `identity.select.rules` wins by Setting's own rule.
- The home address inside the vault (the old `own_app` handle, born live): not built.
- Two requests for one free address in one moment: each calls `provision` under its own key before either row is
  written; the second act's batch is then refused by the Store (one row per address). Whether the filler's inner
  act of a refused outer act is taken back is the core's; no test here tries it.
- Two machines: a requested address whose make made nothing is DELETED (its life has no step from requested to
  ended); on a vault with two machines a deleted row comes back from the other machine at the next exchange (the
  core's limit, said in the fan-out's rules). It comes back as requested, and the look-up asks `prove` again.
- A doubt: `identity.pin` names `identity.repin` as its undo (the brief's "the owner's change"). A repin replaces a
  passport; it cannot take one away.
- `check_free` reads an address's row whatever its place (one holder in the vault): a caller who asks for an
  address that stands elsewhere learns that it is taken or held back, and nothing more. An address is asked for
  again only at the place its row stands at.

## The test provider (`tests/identity/harness.rs`), and what it answers as

A small pack `mailboxes` that fills `identity.provider`. Its shapes are read from the names page of the pack
`native-mail` in the fan-out (the one filler that is built): the make is a send with no way back
(`checkin.class.outbound_send`, `OneWay`); `provision` answers `Held { login, reference }` or `Unknown { reference }`
and, under a key it holds a row for, makes nothing again; `prove` answers `Held` only when it is handed its own
reference back, else `CannotTell`, and never `NotHeld`; in one mode `release` is a read entry that refuses with
`identity.not_offered`; in one mode its make makes nothing and its own job says so. It differs from that provider in
two things, said here: its reference is derived from the request's key (the real one names a server and an account),
and it gives a login's handle (the real one gives none).

## The names other packs lean on

Verbs: `identity.select`, `identity.pin`, `identity.repin`, `identity.bind`, `identity.unbind`, `identity.request`,
`identity.release`, `identity.rotate`, `identity.read` (the standing a sender reads: `ReadArgs::Address`, field
`standing`), `identity.signal.note`. The job `identity.settle`. Kinds: `identity.address`, `identity.passport`,
`identity.signal`. Keys: `identity.select.rules`, `identity.release.hold` (risky), `identity.delegated.start_mode`
(risky), `identity.standing.marks`, `identity.standing.warmup`, `identity.settle.after_ms`. The port
`identity.provider`: `describe`, `provision`, `prove`, `release`, `signals`, filled by the pack that provides a kind
of address, and `make_told`, filled by this pack and CALLED by a provider. The forms are in `src/forms.rs`, postcard,
fields in the order written; the provider's reference is the last field of `Provisioned::Held`,
`Provisioned::Unknown`, `Proved::Held`, `ProveRequest` and `ReleaseRequest`, always written. The id of an address:
`address_id(platform, address)`.

Choices: `// CHOICE[chid-passport-row]` (the passport is a row of a table read by the thread's readers, not a
Claim: a thread is another pack's row, and one key per thread is what makes "one passport" hold);
`identity.settle` is an armed job, not a verb the Gate calls with an outcome (`// CHOICE[chid-settle]`).

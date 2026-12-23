# pack-vault-federation (`fed`): notes of the first build and of its mend runs

Three numbers, on the builders' machine, at the mend run: 2,109 lines of Rust, tests apart (2,056 at the first
build; the mend run added 53: the declaration, the forms and the body; the rest are the pure rules ported ahead,
`PORTED.md`), and 1,282 lines of tests (968 at the first build), against 9,795 old lines of the rows this pack
carries (the PORT and REWRITE rows of the brief's section 3, summed in the table below; the brief counts 40,476 for
the whole map row, of which 29,428 are the core's). `cargo check -p pack-vault-federation` after a one-line edit:
0.87 s at the first build (the median of three in ONE run of `tools/crate_seconds.sh`); NOT measured again in the
mend run. Its tests: `tools/test_change.py` for the pack took 4.6 s and 7.8 s in two runs of the mend run (load 17
to 20), and 118.9 s once, right after a merge that rebuilt the core. 62 tests pass: 42 unit (5 of them
properties) and 20 in the one binary under `tests/`, each of which opens rooted vaults through the base host and
the real Gate (`tests/gate/sentences.rs`: the doors of the first build; `tests/gate/mends.rs`: the doors of the
mend run).

THE LAST MEND RUN OF THIS WAVE (after two second readings of the mend run): on the builders' machine,
`tools/test_change.py` for the pack took 4.9 s and 17.8 s in two runs (load 22 and 55) and 112.8 s once, right after
the merge that rebuilt the core; 69 tests pass: 43 unit and 26 in the one binary under `tests/` (`tests/gate/fail_closed.rs`:
the six doors of this run, the first four seen to FAIL on the tree as it stood). `cargo check` was not measured
again. What it changed is in the sections below: an offer is kept only where every place it names is a project the
act is shown; no key record is kept in any row or held call; no verb declares an undo; a malformed frame is refused
before a hold; a withdrawal keeps the row's lineage; the bound of 64 is per place; a redeem finds the vault's own
invite at any place the act is shown. What it left open is said where it belongs, and in `PORTED.md`.

THE PACK PREPARES AND SHOWS; IT AUTHORIZES NOTHING. A pact with another vault is Grant's: its terms, its id, its
state and how it ends are the core's own forms (`core_pack_api::decls::grant`), both Owners sign them in Grant's own
acts, and no row of this pack makes a pact live, signs one, folds a state of one or stands for one. What the pack
keeps is data an Owner prepared: an offer of terms, an invite (the hash of a link's token), and the link between one
person in both vaults. IN THIS BUILD NOTHING LEAVES THE VAULT: no offer is sent, nothing is delivered, nothing
arrives, and no test plays a second vault. `fed.accept` and `fed.end` are declared CLOSED: reads that refuse
`fed.pact_act_not_joined`, because each is one of Grant's signed acts and the Gate offers none to a pack yet.

Every verb is the Owner's own call: the proved actor is an Owner and the call was not made by another pack's body.
A power given by name does not make a verb a member's (as every move of a pact is the Owner's in Grant's fold).

## The gate, sentence by sentence (the pack's brief, section 6)

PASSED is written only for a test through the base host and the real Gate that asserts on the side that matters.
No sentence is passed whole in this build: every one of them needs a second vault, and none exists here.

| # | result | the test and what it witnesses | what it does NOT witness |
|---|---|---|---|
| 1 | NOT PASSED: G52-J6 | none | nothing: no signature exists to wait for |
| 2 | NOT PASSED: G59, G8, G19, G5 | none | nothing arrives |
| 3 | NOT PASSED: G52-J6 (then G59) | properties on values only: `a_narrowing_that_drops_shares_goes_deeper_or_drops_powers_stays_within_the_ceiling`, `a_share_at_a_place_the_ceiling_does_not_hold_is_no_narrowing`, `a_power_more_the_place_above_another_project_or_the_other_side_is_no_narrowing_and_a_share_inside_is` (expected cases written out; neither calls the rule's own `covered`), `the_same_shares_under_another_epoch_or_opening_are_no_narrowing` | no narrowing is signed and no row leaves or stays |
| 4 | NOT PASSED: G52-J6; the stale mark G59, G96, G2 | none (the rule of the mark is `received_place`, on values) | everything |
| 5 | NOT PASSED: G59, G19 | none | everything |
| 6 | NOT PASSED: G59, G19, G5; ON VALUES ONLY | `an_ask_answered_decline_with_a_reason_is_declined_at_the_sender_and_erases_nothing_on_values`; `a_delete_asked_by_a_peer_for_a_row_that_peer_did_not_deliver_is_refused_on_values` | no row: a row of `fed.delivered` or `fed.unsend` cannot exist truthfully before a delivery does, so neither kind is declared and neither half goes through the Gate |
| 7 | PART: the unsigned half PASSED; the signed half NOT PASSED: G52-J6 | `a_member_who_is_not_an_owner_can_neither_offer_accept_nor_end_and_reads_no_offer`: the Owner's offer stands and his accept and end reach the body; a member by the role alone is refused at the Grant (`grant.missing_power`) at offer, accept, end and read; a member whom the Owner gave the four powers by name is refused by the body (`fed.owner_only`); the stored rows are one offer, as the Owner left it, and no stored row of any table holds the terms a member handed in. `a_member_and_the_linked_person_read_no_offer_no_invite_and_no_link_by_the_packs_read_given_by_name`: the pack's read, given by name, is refused to a member and to the linked person by the body | that a member cannot SIGN a pact's act: accept and end are closed for everyone. AND WHAT A HELD CALL OF A MEMBER KEEPS: a member whom the Owner gave a power of the pack's by name can have a well-formed write HELD (where a policy asks) before the body refuses it `fed.owner_only`; the Gate's row of the held call keeps its whole input until the ask is answered or lapses: the terms (ids of the two vaults, of the opening and of places; never a key record, a frame with one is refused before the hold). The contract has no way to declare "the Owner's own call only" that the Gate judges before a hold: FED-N5. A HELD make or redeem is NOT clear of an erased place until its ask ends: the Gate's row of the held call keeps its whole input, and a hold names no rows, so the id of a project erased meanwhile stays in the held frame until the ask is answered or lapses (FED-N6). |
| 8 | PART: the first half PASSED; the second NOT PASSED: G59 | `an_erase_of_a_person_removes_their_person_link_from_every_stored_row`: the other vault's id of the person is found in the link's stored row; with the body switched off, after the erase of the person's row no stored row of any table holds it and no row of the pack's kinds stands | a received place: none exists |
| 9 | NOT PASSED: G59, G8 | none | everything; the key `fed.received.stays_foreign` is not declared until the verb that reads it lands |

The four every pack owes, on the pack's own rows: installed and used with no step by hand
(`installed_with_no_step_by_hand_the_owner_prepares_an_offer_and_reads_it_open`); close, reopen and tick with the
same result once (`closed_reopened_and_ticked_the_offer_the_invite_and_the_link_read_the_same_once`); a second
reader who must not see does not see (sentence 7's two tests: in the same place without the power, and with the
power by name over the whole vault); an erase reaches everything with the body switched off (sentence 8's test, for
the link, and the mend runs' tests for an offer, an invite made at a project and a link named by its person there; see below).

Also proved through the Gate: the life of an offer, whose withdrawal is declared one-way with the loss of data
with no copy (the row forgets what it showed; the same terms made again open the same offer)
(`an_offer_withdrawn_keeps_no_place_and_no_key_record_and_the_same_terms_made_again_open_it_again`), an act that stays
where it was judged (`an_offer_and_an_invite_are_not_read_withdrawn_or_revoked_from_a_place_apart`), terms that do
not hold
(`terms_with_no_epoch_with_one_vault_twice_or_with_a_base_place_are_refused_and_nothing_is_kept`), the life of an
invite and a redeem (`an_invite_is_made_revoked_and_made_again_and_a_link_that_is_no_invite_of_this_vault_is_prepared_as_an_unverified_draft`),
the life of a link (`a_link_is_proposed_confirmed_by_the_owner_removed_and_proposed_again`).

GRANT'S FOLD IS NOT CALLED BY THE PROPERTIES. A pack's contract does not reach it, and its moves are filled only by
signed acts, which no test can make before the Gate joins them. The properties hold the pack's own functions to the
fold's stated rule ("inside one share of the ceiling: its place inside that share's place, its powers among its
powers", `core/core-grant/src/pact.rs`), not to its code.

## The old lines each piece stands for (old paths at commit fc850abbb26)

| piece | new lines (code) | old lines | old files |
|---|---|---|---|
| the declaration, the forms, the body's entry | `lib.rs` 131, `declaration.rs` 76, `forms.rs` 170, `body/mod.rs` 120 | 1,415 | `crates/oneiron/src/federation/mod.rs`, `tables.rs`, `setting_keys.rs`; `crates/oneiron-verb-wire/src/federation/`; `crates/oneiron-records/src/federation/` (REWRITE) |
| the offer and the invite as rows; the terms' rules | `body/offer.rs` 135, `pact_terms.rs` 98 | 987 | `crates/oneiron/src/authority/slip_vault/connect.rs`, `connect_lifecycle.rs`; `crates/oneiron/src/federation/connect_proposal.rs` |
| the link between one person in both vaults | `body/link.rs` 84, `person_link.rs` 132 | 1,428 | `crates/oneiron/src/federation/coreference.rs`, `coreference/`; `crates/oneiron/src/note/coreference/` |
| the ask to delete | `unsend.rs` 554, `diverged_copy_ask.rs` 48 | 2,946 | `crates/oneiron/src/deletion/coop_delivery.rs`, `coop_delivery/`, `coop_request.rs`, `coop_reply.rs`, `coop_succession.rs`; `crates/oneiron/src/inbox/outbox_ask.rs` |
| the place of what arrived and its stale mark | `received_place.rs` 154 | 912 | `crates/oneiron/src/federation/stale.rs`, `foreign_world.rs`, `holdings.rs` |
| what was delivered, and a peer's delete | `delivery_ledger.rs` 68 | 409 | `crates/oneiron/src/federation/delivery_record.rs`, `courtesy_scope.rs` (the rule FED-I9 is read from `delete_authority.rs`, a file the brief drops as the core's and that is not counted here) |
| the label of who the other party is | `relationship_label.rs` 81 | 343 | `crates/oneiron/src/federation/relationships.rs` |
| the inquiry edge | `inquiry_edge.rs` 94 | 293 | `crates/oneiron/src/federation/grant/inquiry_terms.rs`; `shared_act/membership/invitation/inquiry_edge.rs` |
| the wrapper that crosses | `guest_envelope.rs` 111 | 153 | `crates/oneiron/src/federation/guest.rs` |
| a guest's standing (Grant's now) | 0 | 909 | `crates/oneiron/src/federation/connect_grant.rs`, `connect_grant/` |

Sum: 2,056 new against 9,795 old at the first build (the table's own counts are of that build); 2,109 at the mend run.

## Which code runs today, and which waits

Called by a verb today: `declaration.rs`, `forms.rs`, `body/`, and of the pure rules `pact_terms::{check_terms,
offer_id}`. Tested on values and called by no verb yet, each with the need it waits for:
- `pact_terms::{check_narrow, covered, check_rescope}`: `fed.narrow` and `fed.rescope` (G52-J6: they read the signed
  ceiling and the epoch from the scoped read of one pact).
- `unsend`, `diverged_copy_ask`, `delivery_ledger`, `received_place`, `guest_envelope`, `inquiry_edge`: the ask to
  delete, the delivery and what arrives (G59 and its family: G96, G8, G19, G5).
- `person_link::{LinkShare, link_shared_for_pact, unlink_plan, ..}`: sharing a link under one live pact (FED-I7;
  G52-J6 and G59). `relationship_label`: the kind `fed.relationship`, not declared (below).

## The Settings: none declared, and the verb that brings each

A key is offered only where code of this build reads it (the guide). No live verb reads one of the brief's seven,
so the declaration offers NONE since the mend run: a switch that changes nothing would look like a guard, and
three of them carried the RISKY mark. Each comes back with the verb that reads it, at the vault, with today's
value as its default:
- `fed.wrapper.strips_vault_shape` (RISKY, Bool, true; a secret leaving): `fed.deliver`, where the wrapper is built.
- `fed.received.stays_foreign` (RISKY, Bool, true; a secret leaving, outside text steering an agent): the way in
  for what arrives (`fed.deliver` on the receiving side) and the read of a received place.
- `fed.peer_delete.only_own_delivery` (RISKY, Bool, true; data with no copy): `fed.unsend.answer` at the receiver
  (`delivery_ledger::peer_delete_admitted` takes its value).
- `fed.unsend.reply` (normal, Name, `ask`): `fed.unsend.answer` (`unsend::ReplySetting::from_value`).
- `fed.unsend.retry_until_s` (normal, Int, 604,800: 7 days, old `crates/oneiron/src/deletion/setting_keys.rs` lines
  24 to 35): the job `fed.unsend.retry` (`unsend::state_after_try`).
- `fed.stale.left_out` (normal, Bool, true): the read of a received place (`received_place::reads_stale`).
- `fed.invite.ends` (normal, Name, `when_revoked_or_ended`): the entry that hears the end of a pact, with
  `fed.end`. THE LIVE INVITE VERBS DO NOT READ IT: the brief gives this key one value, and that value is what the
  code does (an invite lives until it is revoked; "or ended" needs a pact, which no row of this build is). A read
  of a key with one value changes nothing, and a test could change it only to a value the brief does not name.

## What stays after an erase, and why

- A link (`fed.person_link`) goes with the erase of EITHER person: it is written from the person here and, when
  `there` is a person of this vault the act is shown, from that person's row too (sentence 8's test;
  `a_link_that_names_a_person_of_this_vault_as_there_goes_with_that_persons_erase_with_the_body_switched_off`). A
  `there` that is no person the act is shown is what the Owner typed: an id of ANOTHER vault's person, not an id
  of this vault; it stays in the row until the erase of the person here.
  A link whose other vault is a project or a person of this vault, or whose `there` is a row of this vault that is
  no person, is refused, `fed.id_of_this_vault`
  (`a_link_whose_other_vault_is_an_id_of_this_vault_or_whose_there_is_a_project_here_is_refused`).
- An offer or an invite made AT ONE PROJECT is also written from that project's row, whatever the terms show: the
  erase of the project it sits at takes it
  (`an_offer_made_at_one_project_that_shows_another_goes_with_the_erase_of_the_project_it_was_made_at`). One made
  at any finer place (a room, a facet, a project the act is not shown) is refused, `fed.place_not_resolved`.
- An offer (`fed.offer`), OPEN OR WITHDRAWN, goes with the erase of EVERY place it names. FAIL CLOSED since the
  last mend run: terms are kept only if every share, on either side, names exactly one project whose row the act's
  view shows, in that project's world and nothing finer; the offer is written from each such row with Memory's
  move. A project erased BEFORE the draft, a project that is not there, a room and a facet are refused
  (`fed.place_not_resolved`), for `fed.offer.make` and `fed.invite.redeem` alike, and nothing is stored
  (`terms_that_name_an_erased_project_a_project_that_is_not_there_a_room_or_a_facet_are_refused_and_no_row_keeps_the_id`).
  The erase is proved with the body switched off: after it no stored row of the pack holds the project's id and no
  stored row of any table holds the offer's opening.
- A WITHDRAWAL KEEPS THE LINEAGE THE ROW HAS. The withdrawn row drops what each side shows and is written from the
  sources Memory names for the row as it stands (`sources_of`), not from what the terms resolve to now. A source the
  withdrawing act is not shown is not named by the body and is not dropped: Memory's put again keeps the old lineage
  standing where the write adds nothing to it, or refuses the move before the commit (its own word). Proved for a
  project the act is shown (`a_withdrawn_offer_names_its_project_in_its_own_row_no_more_and_still_goes_with_the_projects_erase`);
  NOT met in a test for a source the act is not shown: the Owner, who alone withdraws, is shown his projects, and
  no door of this build makes a project he is not shown.
- NO KEY RECORD IS KEPT, in no row and in no held call. A party's key record is bytes a caller chooses, and the
  contract offers no check that bytes are a public key (FED-N3). Terms that carry one are refused by the body
  (`fed.key_record_not_kept`), and the pack's `reads_input` says no to them, so where a policy would hold the write
  the Gate refuses the frame first (`gate.input_unreadable`) and holds nothing
  (`terms_that_carry_a_key_record_are_refused_and_no_stored_row_and_no_held_call_keeps_its_bytes`: marker bytes in
  a key, a scan of every stored row). The way taken is narrower than leaving the keys out of the stored draft: a
  draft stored without its keys would still leave them in a held call's input. Terms are prepared with both key
  records empty; the key records join at the signed act (G52-J6), checked by the core.
- WHAT CANNOT BE OFFERED until the needs land: a room or a facet (FED-N4: no row a body can write from stands for
  such a place); ANY place of the other vault (FED-N1: the pack is not told which party this vault is, so every
  share of both sides must resolve here, and terms in which the other vault shows something are refused); terms
  with a key record (FED-N3). What can be: terms in which the shares name projects of this vault the Owner's act
  is shown. NOT terms that show nothing (`fed.terms_show_nothing`, at the body and in the Gate's question before a
  hold): they name no place, so no erase would ever reach their opening, their two vaults or a redeem's link
  (`terms_that_show_nothing_on_either_side_are_refused_by_a_make_and_a_redeem_and_no_table_keeps_their_ids`).
- AN ID OF THIS VAULT IS NO OPENING, PARTY OR LINK. An opening, a party's vault or a link (of a redeem or an invite)
  that is the id of a project or a person of this vault the act is shown is REFUSED, `fed.id_of_this_vault`, not
  written from that row: those ids name the pact and vaults, such an id is the caller's mistake, and a row written
  from it would go with an erase by the accident of an id
  (`an_opening_a_party_or_a_link_that_is_a_project_or_a_person_of_this_vault_is_refused_and_nothing_is_kept`). An id
  of a row the act is NOT shown is not seen by the check: it reads as another vault's.
- A HELD make or redeem is NOT clear of an erased place until its ask ends: the Gate's row of the held call keeps its whole input, and a hold names no rows, so the id of a project erased meanwhile stays in the held frame until the ask is answered or lapses (FED-N6).
- An invite (`fed.invite`) made AT ONE PROJECT is written from that project's row (its kind goes with projects),
  and a revoke keeps the lineage the row has (Memory's `sources_of`, and always the project of its place, its one
  source, so an invite an earlier build wrote from nothing is tied to it, never refused): the project's erase takes it,
  open or revoked, with the body switched off
  (`an_invite_made_at_a_project_goes_with_that_projects_erase_with_the_body_switched_off_open_or_revoked`). An
  invite made at the vault's own level (the whole of a world) is written from nothing: its row holds the link's
  hash, a state and a moment, no id of a person or a place (its key is a fingerprint of the place). An invite at
  any finer place (a room, a facet, a project the act is not shown) is refused, `fed.place_not_resolved`. Who made
  it is in the Gate's receipt, not in the row.
- A WITHDRAWAL NEVER DROPS A LINEAGE IT CANNOT READ: an offer written from a place whose sources Memory does not
  answer is refused, `fed.sources_not_answered`, and nothing changes (the Owner's way out is the erase of the
  project). No door of this build makes Memory
  give no answer for a row its view gives that names a source, so this is proved on values
  (`a_row_written_from_a_place_whose_sources_memory_does_not_answer_is_not_written_again`).
- A removed link keeps its row (the three ids and the state `Removed`) until the person's erase: a row that a body
  deletes comes back from a second machine at the next exchange, a state does not.

## The bounds of this pack (ceilings in code, on what a caller chooses)

These two are bounds of THIS pack, not rules of the old route: 4,096 shares for each side of the terms
(`fed.too_large`), and 64 open offers PER PLACE (`fed.too_many_open_offers`; the next is taken after one
withdrawal; terms that stand open are answered, not counted again). The 64 are counted among the rows AT the place
the make writes to, the call's place: offers at a place inside it or above it have their own count
(`the_bound_on_open_offers_counts_the_rows_at_the_place_of_the_make_alone`). The bound on a key record is gone with
the key record. NOT DONE: withdrawn rows are not counted, not bounded and never dropped, and a make still reads and
decodes every offer the act's view gives to count the open ones at its place (the key of a row is a fingerprint of
its place and id, so no prefix names a place); a count kept in a row, or a key that starts with the place, is owed.

## What the mend run changed in what a caller sees

- NO VERB DECLARES AN UNDO (the last mend run). Every write answers the member `changed`; a call that found the row
  standing writes nothing and answers `changed: false`. The core reads a verb's declared undo before the body ran,
  one undo for all the verb's cases, so the undo of a call that wrote nothing took the row an EARLIER act wrote:
  seen in `the_declared_undo_of_a_make_that_changed_nothing_does_not_take_the_offer_an_earlier_act_made` before the
  mend (the first act's offer read withdrawn). Every write but the withdrawal (one-way) now declares
  `Undo::Unstated`, which holds on silence, until an undo can be bound to the change it undoes (the need
  DOCED-UNDO-BY-CASE, filed by the lead). BY HAND, the Owner takes back: an offer or a draft with
  `fed.offer.withdraw` (one-way: the same terms made again open it again); an invite with `fed.invite.revoke`
  (and `fed.invite.make` opens it again); a link with `fed.link.remove`.
- `fed.invite.redeem` IS THE PREPARATION OF A LOCAL DRAFT from a link the Owner was handed. NOTHING IS VERIFIED
  before the way in for another vault's rows (G59): not where the link came from, not that its invite lives. The
  one check is local: the link is not an invite this vault holds as its own, at ANY place the act's view gives
  (`a_link_this_vault_made_at_another_place_than_the_redeems_is_refused_as_the_vaults_own`: an invite's key holds
  its place, so the link is looked for among the invites, each decoded). The draft's origin says so
  (`OfferOrigin::UnverifiedLink`). On terms that stand open already, in either order, the row is left as it
  stands and the answer gives its own origin: a redeem never takes over an offer the Owner made. A draft is
  kept under the same rules as an offer (every place a shown project, no key record).
- `slate.draft` of `grant-slate` IS ANOTHER DRAFT, and the call is not made: it drafts a slate of modes for ONE
  ACTOR's tools and powers (`DraftArgs { description: Description }`: a tool server, an agent or a pack, with its
  things and their data classes), not the terms of a pact between two vaults (two parties, places, a guest's
  powers). Nothing of `PactTerms` fits its form and it keeps no terms, so there is no second draft of one thing
  here. A slate for the other vault's guest as an actor is a different, later piece (it needs a guest: G59).
- `fed.offer.withdraw` IS OF THE CLASS OF DELETING ITEMS (it drops the only stored copy of the shares and key
  records); one-way and the loss of data with no copy stay. WHO ANSWERS FIRST, proved for a member: with no power
  of the pack's, the Grant (`grant.missing_power`); with the power by name, the CLASS (held where the policy on
  deleting items asks, whatever the policy on reversible work says), and only after the Owner's yes the body
  (`fed.owner_only`). Where deleting never asks, the body refuses at once.
- A LINK STAYS PROVISIONAL. The far end is an id the caller hands in. `fed.link.confirm` records the yes of
  THIS vault's Owner alone (`ConfirmedHere`); no verb of this build writes a state that is a linked pair, and
  `LinkStateSeen::is_linked_pair` is false for EVERY state of this build, so the door
  `a_link_confirmed_by_this_side_alone_reads_confirmed_here_and_no_state_of_this_build_is_a_linked_pair` proves the
  states a link passes through, not a cut: its assertion on `is_linked_pair` cannot fail before a state of two
  proofs exists. What the run that joins the peer's verified yes
  (G59) owes is written there: both ends proved persons, two different authors, both Owners' yes to the exact
  pair (old `crates/oneiron/src/federation/coreference.rs` and `crates/oneiron/src/note/coreference/access.rs`).

## What is NOT done, each with its reason

- Every sentence of the gate but the two parts above: the needs in the table. No stand-in pact, no second vault
  played by a test, no ignored test.
- `fed.accept`, `fed.end`: closed. `fed.rescope`, `fed.narrow`, `fed.promote`, `fed.link.share`, `fed.deliver`,
  `fed.unsend.ask`, `fed.unsend.answer`, `fed.inquiry.tell`, `fed.inquiry.told`, the job `fed.unsend.retry`, the
  port `fed.exit` and the table of outside requests: not declared. Declared, each would be a verb no code ends in.
- The kinds `fed.relationship`, `fed.received_place`, `fed.delivered`, `fed.unsend`: not declared. The brief's
  `fed.relationship` mirrors a pact's state and epoch in a row of the pack's: that row would be a copy of the pact's
  authority, and its label in the Owner's own words is content that no erase would reach in a plain table. A next
  run declares it as an entity of Memory's with the label and no state, or reads the state from Grant each time.
- The draft with `grant-slate` at a redeem (`slate.draft`): not made, and not the same draft (above).
- `fed.offer.make` from another pack's body (the pack `build-cache`): refused `fed.owner_only`. It opens in the run
  that proves it with a calling pack beside it.
- That THIS vault is a party of the terms it prepares: not checked; a body is not told its vault's id (FED-N1).
  Until then every share of both sides must be a project this act is shown, so no place of the other vault is offered.
- A malformed frame is refused before a hold: one pure decoder reads a verb's arguments for the Gate's question
  (`reads_input`) and for the body (`a_write_whose_arguments_do_not_read_as_the_verbs_form_is_refused_before_a_hold`).
- "One live pact per peer" (old FIX 3016, `require_one_connect_per_peer`): not held by the pack, which reads no
  pact. It is Grant's to hold.
- `fed.link.put` by anyone but the Owner (the proposals of a consolidation run, old
  `crates/oneiron/src/federation/coreference/consolidated.rs`): not built; today the Owner both proposes and
  confirms.
- A member's own read of a link about themselves: not built (FED-N2).
- Not carried, as the brief and `PORTED.md` say: `relationships.rs` lines 99 to 150 (a label mapped to a trust
  class; a list of cases for the core's circles) and the succession walk of a peer's change of keys (no core form
  for a peer's new keys yet).

## A link is not a Claim of Memory's

The brief declares `fed.person_link` as a Claim. Built so first, a test through the base host showed that the
core's own reads (`memory.read_by_kind`, `memory.read_row`) gave the claim to a plain member at the vault's level,
in the strictest band too. A link is the Owner's to read and holds ids and a state, no word, so it is a row of the
pack's own table, written from the person's row with Memory's move: the core's reads give it to nobody, the
pack's read gives it to the Owner, and the person's erase takes it. SINCE THE MEND RUN the kind declares NO shared
reader rule: `ReadersOfSources` is one of the two rules by which the core hands a kind to every pack that hears
it, so a hearing pack whose reader may read the person was handed the link. Now a hearing pack is handed none.

## The names other packs lean on

No port, no kind that another pack hears. `build-cache` will call `fed.offer.make` (input `OfferArgs { terms:
PactTerms }`, answer `OfferAnswer { offer, pact, epoch, state, origin, changed }`); today only the Owner's own call passes. An answer
with `state: Open` means "prepared, not live": a pact's state is read from Grant, never from a row of `fed`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A call another pack's body makes inside an owner's act is not the owner's own call for offers, invites and links. Guard: `tests::a_nested_call_is_not_the_owners_own::a_nested_bodys_read_of_offers_invites_and_links_is_not_the_owners_own_call`. Break: in `src/body/mod.rs`, `access`, `if act.core.called_by_a_body() {` becomes `if false && act.core.called_by_a_body() {`.

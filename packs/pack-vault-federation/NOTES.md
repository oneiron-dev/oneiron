# pack-vault-federation (`fed`): notes of the first build and of its mend run

Three numbers, on the builders' machine, at the mend run: 2,109 lines of Rust, tests apart (2,056 at the first
build; the mend run added 53: the declaration, the forms and the body; the rest are the pure rules ported ahead,
`PORTED.md`), and 1,253 lines of tests (968 at the first build), against 9,795 old lines of the rows this pack
carries (the PORT and REWRITE rows of the brief's section 3, summed in the table below; the brief counts 40,476 for
the whole map row, of which 29,428 are the core's). `cargo check -p pack-vault-federation` after a one-line edit:
0.87 s at the first build (the median of three in ONE run of `tools/crate_seconds.sh`); NOT measured again in the
mend run. Its tests: `tools/test_change.py` for the pack took 4.6 s and 7.8 s in two runs of the mend run (load 17
to 20), and 118.9 s once, right after a merge that rebuilt the core. 61 tests pass: 42 unit (5 of them
properties) and 19 in the one binary under `tests/`, each of which opens rooted vaults through the base host and
the real Gate (`tests/gate/sentences.rs`: the doors of the first build; `tests/gate/mends.rs`: the doors of the
mend run).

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
| 7 | PART: the unsigned half PASSED; the signed half NOT PASSED: G52-J6 | `a_member_who_is_not_an_owner_can_neither_offer_accept_nor_end_and_reads_no_offer`: the Owner's offer stands and his accept and end reach the body; a member by the role alone is refused at the Grant (`grant.missing_power`) at offer, accept, end and read; a member whom the Owner gave the four powers by name is refused by the body (`fed.owner_only`); the stored rows are one offer, as the Owner left it, and no stored row of any table holds the terms a member handed in. `a_member_and_the_linked_person_read_no_offer_no_invite_and_no_link_by_the_packs_read_given_by_name`: neither member is given the offer by the core's own reads | that a member cannot SIGN a pact's act: accept and end are closed for everyone |
| 8 | PART: the first half PASSED; the second NOT PASSED: G59 | `an_erase_of_a_person_removes_their_person_link_from_every_stored_row`: the other vault's id of the person is found in the link's stored row; with the body switched off, after the erase of the person's row no stored row of any table holds it and no row of the pack's kinds stands | a received place: none exists |
| 9 | NOT PASSED: G59, G8 | none | everything; the key `fed.received.stays_foreign` is not declared until the verb that reads it lands |

The four every pack owes, on the pack's own rows: installed and used with no step by hand
(`installed_with_no_step_by_hand_the_owner_prepares_an_offer_and_reads_it_open`); close, reopen and tick with the
same result once (`closed_reopened_and_ticked_the_offer_the_invite_and_the_link_read_the_same_once`); a second
reader who must not see does not see (sentence 7's two tests: in the same place without the power, and with the
power by name over the whole vault); an erase reaches everything with the body switched off (sentence 8's test, for
the link, and the mend run's test for an offer; an invite holds a hash and a state and is reached by no erase, see below).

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

- A link (`fed.person_link`) goes with the erase of the person here: proved by the scan of every stored row.
- An offer (`fed.offer`), OPEN OR WITHDRAWN, goes with the erase of each PROJECT of this vault its shares name: it
  is written from that project's row with Memory's move (a project the act is shown here; the pack is not told
  which party this vault is, so it looks on both sides). Proved with the body switched off: after the erase no
  stored row of the pack holds the project's id, and no stored row of any table holds the offer's opening or a
  party's key record. A withdrawn row drops what each side shows and both key records from its own bytes and KEEPS
  its lineage (a body can drop no row of lineage; the Gate refuses it): the erase of the project takes it too.
- LIMITS OF THAT, each kept until its need lands:
  - A share that names NO project of this vault (a room on the relationship axis, a facet, a whole world, or a
    project of the other vault) gives the offer no source: no row of Memory's stands for such a place that a body
    can write from (FED-N4). Its ids stay in the OPEN row until the Owner withdraws it.
  - A project that stops standing WITHOUT an erase, while every other project of the offer does too, leaves a
    withdrawal or a second make with no source to write from, and the Gate refuses the put that would drop the
    lineage (`gate.not_your_table`). Not met in a test; the erase of the project, which takes the row, is the way out.
  - STORED UNVERIFIED: a party's key record. It is bytes of the core's own form (`PactParty.key`) that a caller
    chooses, up to 65,536 for each party. The contract offers no decoder that takes bytes as a public key record
    (looked for in `core-pack-api`, the contract's declarations and rows, and the news of the encryption switch:
    the decoder is the core's own and not offered to a pack), and the pack writes no parser of its own: FED-N3
    stays the need. An open offer's row holds them as they were handed in; the withdrawal and the erase of a
    shown project drop them.
- An invite (`fed.invite`) is reached by no erase: it holds a hash, a state and a moment, no id of a person or a
  place. Who made it is in the Gate's receipt, not in the row.
- A removed link keeps its row (the three ids and the state `Removed`) until the person's erase: a row that a body
  deletes comes back from a second machine at the next exchange, a state does not.

## The bounds of this pack (ceilings in code, on what a caller chooses)

These three are bounds of THIS pack, not rules of the old route: 4,096 shares for each side of the terms
(`fed.too_large`), 65,536 bytes for a party's key record (`fed.too_large`; it bounds the bytes, it does not show
that they are a key), and 64 open offers at one place (`fed.too_many_open_offers`; the next is taken after one
withdrawal; terms that stand open are answered, not counted again). Withdrawn rows are not counted and not bounded.

## What the mend run changed in what a caller sees

- AN UNDO APPLIES ONLY TO AN ACT THAT WROTE. Every write answers the member `changed`. A call that found the row
  standing (a put of a link that stands, a confirm of a link this side confirmed, a make of an open offer or an
  open invite, a revoke of a revoked invite, a withdrawal of a withdrawn offer, a redeem of terms that stand open)
  writes nothing and answers `changed: false`: "nothing changed". The verb's declared undo would then take back
  ANOTHER call's act, so a caller reads `changed` before it offers an undo. The declaration can say this only in
  words: a verb names one undo for all its cases (the need DOCED-UNDO-BY-CASE, filed by the lead).
- `fed.invite.redeem` IS THE PREPARATION OF A LOCAL DRAFT from a link the Owner was handed. NOTHING IS VERIFIED
  before the way in for another vault's rows (G59): not where the link came from, not that its invite lives. The
  one check is local: the link is not an invite this vault holds as its own. The draft's origin says so
  (`OfferOrigin::UnverifiedLink`). On terms that stand open already, in either order, the row is left as it
  stands and the answer gives its own origin: a redeem never takes over an offer the Owner made, so its undo
  (a withdrawal) reaches only a draft the redeem opened.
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
- A LINK STAYS PROVISIONAL. The far end is an id the caller hands in. `fed.link.confirm` records the consent of
  THIS vault's Owner alone (`ConfirmedHere`); no verb of this build writes a state that is a linked pair, and
  `LinkStateSeen::is_linked_pair` is false for every state. What the run that joins the peer's verified consent
  (G59) owes is written there: both ends proved persons, two different authors, both Owners' consent to the exact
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

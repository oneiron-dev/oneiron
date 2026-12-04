# pack-vault-federation (`fed`): notes of the first build

Three numbers, on the builders' machine: 2,054 lines of Rust, tests apart (714 of them written in this build, and 98 of `pact_terms.rs` written again: the
declaration, the forms, the body; the rest are the pure rules ported ahead, `PORTED.md`), and 969 lines of tests,
against 9,795 old lines of the rows this pack carries (the PORT and REWRITE rows of the brief's section 3, summed
in the table below; the brief counts 40,476 for the whole map row, of which 29,428 are the core's). `cargo check -p pack-vault-federation` after a one-line edit: 0.87 s (the
median of three in ONE run of `tools/crate_seconds.sh`; the workspace's check after such an edit 1.71 s; the tool was
not run three times: one run took 7 minutes on the loaded machine).
Its tests: `cargo test -p` 13.76 s, build and run (the same run of the tool); `tools/test_change.py` after an edit took
between 2.7 s and 25.0 s over seven runs of this build, the machine's load between 16 and 154. 50 tests pass: 40 unit
(5 of them properties) and 10 in the one binary under `tests/`, each of which opens ONE rooted vault through the base host and the real Gate.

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
| 3 | NOT PASSED: G52-J6 (then G59) | properties on values only: `a_narrowing_that_drops_shares_goes_deeper_or_drops_powers_stays_within_the_ceiling`, `a_share_or_a_power_the_ceiling_does_not_give_is_no_narrowing`, `the_same_shares_under_another_epoch_or_opening_are_no_narrowing` | no narrowing is signed and no row leaves or stays |
| 4 | NOT PASSED: G52-J6; the stale mark G59, G96, G2 | none (the rule of the mark is `received_place`, on values) | everything |
| 5 | NOT PASSED: G59, G19 | none | everything |
| 6 | NOT PASSED: G59, G19, G5; ON VALUES ONLY | `an_ask_answered_decline_with_a_reason_is_declined_at_the_sender_and_erases_nothing_on_values`; `a_delete_asked_by_a_peer_for_a_row_that_peer_did_not_deliver_is_refused_on_values` | no row: a row of `fed.delivered` or `fed.unsend` cannot exist truthfully before a delivery does, so neither kind is declared and neither half goes through the Gate |
| 7 | PART: the unsigned half PASSED; the signed half NOT PASSED: G52-J6 | `a_member_who_is_not_an_owner_can_neither_offer_accept_nor_end_and_reads_no_offer`: the Owner's offer stands and his accept and end reach the body; a member by the role alone is refused at the Grant (`grant.missing_power`) at offer, accept, end and read; a member whom the Owner gave the four powers by name is refused by the body (`fed.owner_only`); the stored rows are one offer, as the Owner left it, and no stored row of any table holds the terms a member handed in. `a_member_reads_no_offer_and_no_link_by_the_cores_reads_nor_by_the_packs_read_given_by_name`: neither member is given the offer by the core's own reads | that a member cannot SIGN a pact's act: accept and end are closed for everyone |
| 8 | PART: the first half PASSED; the second NOT PASSED: G59 | `an_erase_of_a_person_removes_their_person_link_from_every_stored_row`: the other vault's id of the person is found in the link's stored row; with the body switched off, after the erase of the person's row no stored row of any table holds it and no row of the pack's kinds stands | a received place: none exists |
| 9 | NOT PASSED: G59, G8 | none | everything; the key `fed.received.stays_foreign` is declared RISKY and read by no code yet |

The four every pack owes, on the pack's own rows: installed and used with no step by hand
(`installed_with_no_step_by_hand_the_owner_prepares_an_offer_and_reads_it_open`); close, reopen and tick with the
same result once (`closed_reopened_and_ticked_the_offer_the_invite_and_the_link_read_the_same_once`); a second
reader who must not see does not see (sentence 7's two tests: in the same place without the power, and with the
power by name over the whole vault); an erase reaches everything with the body switched off (sentence 8's test, for
the link; an offer and an invite are reached by no erase, see below).

Also proved through the Gate: the life of an offer, whose withdrawal is declared one-way with the loss of data
with no copy (the row forgets what it showed; the same terms made again open the same offer)
(`an_offer_withdrawn_keeps_no_place_and_no_key_record_and_the_same_terms_made_again_open_it_again`), an act that stays
where it was judged (`an_offer_and_an_invite_are_not_read_withdrawn_or_revoked_from_a_place_apart`), terms that do
not hold
(`terms_with_no_epoch_with_one_vault_twice_or_with_a_base_place_are_refused_and_nothing_is_kept`), the life of an
invite and a redeem (`an_invite_is_made_revoked_and_made_again_and_only_another_vaults_link_is_redeemed_into_an_offer`),
the life of a link (`a_link_is_proposed_confirmed_by_the_owner_removed_and_proposed_again`).

GRANT'S FOLD IS NOT CALLED BY THE PROPERTIES. A pack's contract does not reach it, and its moves are filled only by
signed acts, which no test can make before the Gate joins them. The properties hold the pack's own functions to the
fold's stated rule ("inside one share of the ceiling: its place inside that share's place, its powers among its
powers", `core/core-grant/src/pact.rs`), not to its code.

## The old lines each piece stands for (old paths at commit fc850abbb26)

| piece | new lines (code) | old lines | old files |
|---|---|---|---|
| the declaration, the forms, the body's entry | `lib.rs` 131, `declaration.rs` 74, `forms.rs` 170, `body/mod.rs` 120 | 1,415 | `crates/oneiron/src/federation/mod.rs`, `tables.rs`, `setting_keys.rs`; `crates/oneiron-verb-wire/src/federation/`; `crates/oneiron-records/src/federation/` (REWRITE) |
| the offer and the invite as rows; the terms' rules | `body/offer.rs` 135, `pact_terms.rs` 98 | 987 | `crates/oneiron/src/authority/slip_vault/connect.rs`, `connect_lifecycle.rs`; `crates/oneiron/src/federation/connect_proposal.rs` |
| the link between one person in both vaults | `body/link.rs` 84, `person_link.rs` 132 | 1,428 | `crates/oneiron/src/federation/coreference.rs`, `coreference/`; `crates/oneiron/src/note/coreference/` |
| the ask to delete | `unsend.rs` 554, `diverged_copy_ask.rs` 48 | 2,946 | `crates/oneiron/src/deletion/coop_delivery.rs`, `coop_delivery/`, `coop_request.rs`, `coop_reply.rs`, `coop_succession.rs`; `crates/oneiron/src/inbox/outbox_ask.rs` |
| the place of what arrived and its stale mark | `received_place.rs` 154 | 912 | `crates/oneiron/src/federation/stale.rs`, `foreign_world.rs`, `holdings.rs` |
| what was delivered, and a peer's delete | `delivery_ledger.rs` 68 | 409 | `crates/oneiron/src/federation/delivery_record.rs`, `courtesy_scope.rs` (the rule FED-I9 is read from `delete_authority.rs`, a file the brief drops as the core's and that is not counted here) |
| the label of who the other party is | `relationship_label.rs` 81 | 343 | `crates/oneiron/src/federation/relationships.rs` |
| the inquiry edge | `inquiry_edge.rs` 94 | 293 | `crates/oneiron/src/federation/grant/inquiry_terms.rs`; `shared_act/membership/invitation/inquiry_edge.rs` |
| the wrapper that crosses | `guest_envelope.rs` 111 | 153 | `crates/oneiron/src/federation/guest.rs` |
| a guest's standing (Grant's now) | 0 | 909 | `crates/oneiron/src/federation/connect_grant.rs`, `connect_grant/` |

Sum: 2,054 new against 9,795 old.

## Which code runs today, and which waits

Called by a verb today: `declaration.rs`, `forms.rs`, `body/`, and of the pure rules `pact_terms::{check_terms,
offer_id}`. Tested on values and called by no verb yet, each with the need it waits for:
- `pact_terms::{check_narrow, covered, check_rescope}`: `fed.narrow` and `fed.rescope` (G52-J6: they read the signed
  ceiling and the epoch from the scoped read of one pact).
- `unsend`, `diverged_copy_ask`, `delivery_ledger`, `received_place`, `guest_envelope`, `inquiry_edge`: the ask to
  delete, the delivery and what arrives (G59 and its family: G96, G8, G19, G5).
- `person_link::{LinkShare, link_shared_for_pact, unlink_plan, ..}`: sharing a link under one live pact (FED-I7;
  G52-J6 and G59). `relationship_label`: the kind `fed.relationship`, not declared (below).

## The Settings

Seven keys, all at the vault, each with today's value as its default. RISKY, on, on is strictest:
`fed.wrapper.strips_vault_shape` (a secret leaving), `fed.received.stays_foreign` (a secret leaving, outside text
steering an agent), `fed.peer_delete.only_own_delivery` (data with no copy). Normal: `fed.unsend.reply` (`ask`),
`fed.unsend.retry_until_s` (604,800: 7 days, old `crates/oneiron/src/deletion/setting_keys.rs` lines 24 to 35),
`fed.stale.left_out` (true), `fed.invite.ends` (`when_revoked_or_ended`). NO VERB READS A KEY THROUGH THE GATE IN
THIS BUILD: nothing crosses and nothing arrives. The pure rules take the values as arguments
(`peer_delete_admitted(.., only_own_delivery)`, `ReplySetting::from_value`, `state_after_try(.., retry_until_s)`,
`reads_stale`). They are declared now so that the three marks are fixed before the code that reads them is written.

## What stays after an erase, and why

- A link (`fed.person_link`) goes with the erase of the person here: proved by the scan of every stored row.
- An offer (`fed.offer`) and an invite (`fed.invite`) are reached by no erase. They hold no word of content and no
  person's id: an offer holds the two vaults' ids and key records, the ids of the places its terms name, a state and
  a moment; an invite holds a hash, a state and a moment. Who prepared them is in the Gate's receipt, not in the row.
  KEPT ON PURPOSE AND A LIMIT: an OPEN offer names places by id, and an erase of a project, or of the contact a
  relationship place stands for, does not reach the offer's row. The Owner's `fed.offer.withdraw` does: a
  withdrawn offer drops what each side shows and both key records and keeps the pact's opening, its epoch, the two
  vaults' ids, the offer's id, a state and a moment (proved: the shared project's id and a party's key record are
  in no stored row after the withdrawal). A SECOND LIMIT: a party's key record is bytes of the core's own form that
  a caller chooses, up to 65,536 for each party, and the pack cannot tell a key from any other bytes (FED-N3): an
  open offer's row holds them as they were handed in.
- A removed link keeps its row (the three ids and the state `Removed`) until the person's erase: a row that a body
  deletes comes back from a second machine at the next exchange, a state does not.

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
- The draft with `grant-slate` at a redeem (`slate.draft`): not made. It is a nested call of another pack's verb
  with forms copied from its names and a test beside that pack; this build stops at the offer's row.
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
pack's own table with a reader rule (`ReadersOfSources`), written from the person's row with Memory's move: the
core's reads give it to nobody, the pack's read gives it to the Owner, and the person's erase takes it.

## The names other packs lean on

No port, no kind that another pack hears. `build-cache` will call `fed.offer.make` (input `OfferArgs { terms:
PactTerms }`, answer `OfferAnswer { offer, pact, epoch, state }`); today only the Owner's own call passes. An answer
with `state: Open` means "prepared, not live": a pact's state is read from Grant, never from a row of `fed`.

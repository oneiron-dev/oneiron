# vault-federation: the pure rules ported ahead of the spine

The first build (the declaration, the body, the doors) is described in `NOTES.md`; this page stays the record of
the pure modules, with what the first build changed in them marked.

This crate holds only the pure rules of the pack's PORT rows (brief `vault-federation`, section 3), ported before
the pack's first build: values in, values out, no row, no call of the core, no clock, no random value, no state.
The spine builder writes the declaration, the body, the verbs and the job, and calls these functions. Old paths
are relative to the old repository at fc850abbb26. Generic `P` is a place, `R` a record, `C` a claim, `G` a Grant:
the spine chooses the core's forms for them. A refusal is a `&'static str` in plain words; the spine maps it to
a declared word.

At the port ahead: 1,474 lines of code and 499 of tests (by `#[cfg(test)]`), 36 unit tests. Check after a one-line edit 0.2 s,
the tests 0.4 s, on the builders' machine.

## One line per module

- `unsend` (554 code, 11 tests). Old: `crates/oneiron/src/deletion/coop_delivery.rs` 1-792 (states, try settle,
  arrival), `coop_delivery/answer.rs` 314-400 (answer shape, FIX 2925), `coop_delivery/setting_answer.rs` and
  `reply_setting.rs` (standing reply), `coop_delivery/leave.rs` 20-45 (leave ask), `crates/oneiron-store/src/deletion/coop_request.rs`
  and `coop_reply.rs` (bodies, bound), `crates/oneiron-verb-wire/src/deletion/coop_delivery/types.rs` (six answers),
  `crates/oneiron-server/src/server/courtesy_delete.rs` 36-47 (status rule). Public:
  `DeliveryState::advance(self, next) -> Option<DeliveryState>`; `ReplyOutcome::delivery_state(self) -> DeliveryState`;
  `Choice::{reply_outcome(self) -> ReplyOutcome, keeps_copies(self) -> bool}`; `Answer<R>` with `Answer::bare(choice,
  reason_code, review_at)`, `Retention<R>`, `FieldRedaction<R>`; `is_reason_code(&str) -> bool`;
  `first_occurrences(&[R]) -> Vec<R>`; `check_answer(&Answer<R>, now: u64) -> Result<(), &str>`;
  `ReplySetting::{from_value(&str) -> ReplySetting, standing_answer(self, now) -> Option<Answer<R>>}`;
  `is_setting_honour(&Answer<R>) -> bool`; `PeerTry::from_status(u16) -> PeerTry`;
  `state_after_try(PeerTry, leg_age_s, retry_until_s) -> DeliveryState`; `Arrival`;
  `file_arriving_ask(filed_body: Option<&[u8]>, arriving_body: &[u8]) -> Arrival`;
  `land_reply(Option<DeliveryState>, ReplyOutcome) -> (Arrival, Option<DeliveryState>)`; `AskOrigin`, `QueueStep`;
  `is_whole_pact_ask(&AskBody, last_epoch) -> bool`; `queue_step(AskOrigin, &AskBody, last_epoch,
  nonce_is_leave_nonce, already_queued) -> Result<QueueStep, &str>`; `AskBody`, `ReplyBody`;
  `check_ask_may_be_signed(pact_ended, epoch_cutoff, last_epoch) -> Result<(), &str>`;
  `ask_names_the_pact(&AskBody, pact, peer_vault, this_vault) -> bool`; `reply_names_the_pact(&ReplyBody, ..) -> bool`;
  `signing_transcript(domain, body) -> Vec<u8>`; `encode_ask`, `encode_reply`, `decode_ask`, `decode_reply`; the
  constants `REASON_CODE_MAX_BYTES` (48), `RETRY_UNTIL_S_DEFAULT` (604,800), `BODY_MAX_BYTES` (32,768),
  `SETTING_DECLINE_CODE`, `SETTING_HONOUR_CODE`, `SETTING_DECLINE_REVIEW_S` (a year), the two signing domains.
  NOT KEPT: the signing and the check against the pinned key (Secret's use `sign`, G5; the core's check of the
  pact's pinned key, G59); the MessagePack bodies with pinned key order (now the workspace's `postcard` with a fixed
  field order, a version byte and the same canonical re-encode check; no peer runs the old wire, so no old reader is
  needed); the page of 256 places and the page nonce (the brief replaces them); the recipient pseudonym and the leave
  nonce (both a hash: the core's fingerprint; the spine derives them and passes `nonce_is_leave_nonce`); the back-off
  `(age / 2)` clamped to 60 s .. 6 h and the claim, lease and retry of a try (Schedule's back-off and the job
  `fed.unsend.retry`, as the brief says); the succession walk after a peer's change of keys (FIX 3014, FIX 5088: no
  core form for a peer's new keys yet; an ask signed again over the same body is still the same ask, by
  `file_arriving_ask`); the Owner re-proved in the writer (FIX 9784, the Gate's); what each answer does to rows
  (the hold, the restriction, the redaction, the deletes one by one, FIX 2924, 2926: rows and the core's delete or
  erase); the six `deletion.*` setting rows (the pack's Settings).
- `diverged_copy_ask` (48 code, 1 test). Old: `crates/oneiron/src/inbox/outbox_ask.rs` 1-115 (FIX 11074). Public:
  `ask_event(copy, owner) -> String`; `copy_of_ask_event(event, owner) -> &str`; `OpenAsk`;
  `settled_asks(&[OpenAsk], waiting: &[String]) -> Vec<usize>` (one pass, a set of `waiting`, no quadratic scan).
  NOT KEPT: raising one ask per live Owner and clearing them (rows and notices: the spine's).
- `person_link` (132 code, 4 tests; its enum `LinkState` went in the first build: a link's state is the one enum
  `forms::LinkStateSeen`). Old: `crates/oneiron/src/federation/coreference.rs` 44-75, 320-540. Public:
  `LinkShare<P>` with `counts_for(&self, source, target, pact, now) -> bool`;
  `window_holds(valid_from, valid_to, now) -> bool`; `link_shared_for_pact(a, b, stored: Fn(&P,&P)->bool,
  &[LinkShare<P>], pact, now) -> bool`; `orientation_to_file(a, b, stored) -> Option<(P, P)>`; `LinkClaimKind`,
  `LinkClaim<P, C>`, `UnlinkPlan<P, C>`; `unlink_plan(a, b, stored, &[LinkClaim<P, C>]) -> Option<UnlinkPlan<P, C>>`.
  NOT KEPT: the weight constant 0.0 (the brief replaces it: a link pools no claims and carries no weight); the
  actor gate and the check that both ends are persons (a read of rows: the spine's); the atomic write of the link
  and its state claim (one batch: the spine's). The old word for the Owner's share of a link is refused by
  `tools/lint_boundaries.py`; the form is named `LinkShare`.
- `received_place` (154 code, 4 tests; its pact state is the core's `PactState` since the first build, and no state of the core's maps to the stale reason `Promoted` until a vault can be started from a pact, G200). Old: `crates/oneiron/src/federation/stale.rs` 13-100, 363-435, 484-595;
  `foreign_world.rs` 120-155; `holdings.rs` 1-114. Public: `StaleReason::of_state(PactState) -> Option<StaleReason>`;
  `StaleMark`; `PactPlaces<P>`; `marks_due(&[PactPlaces<P>], marked: &BTreeSet<P>) -> Vec<(P, StaleMark)>`;
  `reads_stale(Option<&StaleMark>, delivered_by_a_live_pact) -> bool`; `places_named_by_ask(requested,
  received_place_of, asker_base, base_here) -> Option<BTreeSet<P>>`; `Delivered<P, R>`, `HeldPlace<P, R>`;
  `holdings(&[Delivered<P, R>], registered: &[([u8; 32], P)], still_held) -> Vec<HeldPlace<P, R>>`.
  NOT KEPT: the place's id derived by hash with 1,024 tries (the brief replaces it; ids are the core's); the
  mark's time (the row's time is the core's) and its 18-byte wire form (rows are the core's); the marks derived in
  the same snapshot before the sweep commits (H213: an artefact of the old commit order; the mark is work a write
  owes); which places a live pact delivers from its inbound terms (the spine reads it with `pact_terms::own_halves`).
- `pact_terms` (98 code; its properties are in `src/tests.rs`). REWRITTEN IN THE FIRST BUILD over the core's own forms
  (`core_pack_api::decls::grant::{PactTerms, PactShare, PactState}`), after the core gained the pact's forms and fold.
  Old: `crates/oneiron/src/authority/slip_vault/connect.rs` 139-200, 260-411; `connect_lifecycle.rs` 20-256;
  `crates/oneiron/src/federation/connect_grant.rs` 272-276, 350-370. Public: `offer_id(&PactTerms) -> Id`;
  `check_terms(&PactTerms) -> Result<(), TermsFault>` (never a vault with itself and never a base place, FIX 3016; an
  epoch from 1; the ceilings `SHARES_MAX` 4,096 and `KEY_RECORD_MAX_BYTES` 65,536); `covered(&PactShare, ceiling) ->
  bool`; `check_narrow(requested, ceiling) -> Result<(), &str>` (FIX 7933); `check_rescope(PactState, current_epoch,
  offered_epoch) -> Result<(), &str>`. GONE, because the core holds each once now: the pack's own `PactState` with
  `after` and `disconnect` (the fold of a pact's state), `PactTerms<P>` and `DirectionTerms<P>` (the terms),
  `halves_match` and `accept_against_logged` (the match, FIX 7907), `effective_terms` (the terms in force, read
  from the core's `PactView::in_force`), `HeldPact` and the rule "one live pact per peer" of `check_offer` (it reads
  the fold: Grant's), `offer_is_for` (an arriving offer: the way in, G59). NOT KEPT, as before: the slips, the
  gestures and their signatures, the keyed scope digest, the retiring of keys on a revoke (FIX 7907, 7958).
  CHANGED AGAINST THE OLD RULE: old `is_guest_slice` asked the peer's half for at least one named place; one place
  shared one way (the gate's sentence 2) leaves a half empty, so only "never base" is kept, on both halves.
- `delivery_ledger` (68 code, 2 tests; its rule of a peer's delete is tested in `src/tests.rs`). Old: `crates/oneiron/src/federation/delivery_record.rs` 1-60;
  `courtesy_scope.rs` 1-118. Public: `Delivery<P, R, G>` with `covered_by_ask(&self, pact, epoch_cutoff,
  places: Option<&BTreeSet<P>>) -> bool`; `covered_records(ledger, pact, epoch_cutoff, places) -> BTreeSet<R>`;
  `split_covered(records, covered) -> (Vec<R>, Vec<R>)`; ADDED IN THE FIRST BUILD: `peer_delete_admitted(ledger, sender,
  grant, record, only_own_delivery) -> Result<(), &str>` (old FED-I9, `crates/oneiron/src/federation/delete_authority.rs`). NOT KEPT: the hex key and the row's digest (the core's
  rows and fingerprint); the landing of a copied inquiry answer, not registered to the pact (a write: the spine's).
- `relationship_label` (81 code, 3 tests). Old: `crates/oneiron/src/federation/relationships.rs` 26-91 and 333-339.
  Public: `LABEL_MAX_BYTES` (64); `is_label(&str) -> bool`; `Approval`; `Candidate<T, C>`; `MemberRelationship<P, C>`;
  `resolve_member(person_claims, label_claims: Fn(&P) -> Option<Vec<Candidate<String, C>>>) -> MemberRelationship<P, C>`.
  NOT KEPT: the reads and writes of the claims (`bind_member_person`, `put_member_relationship_label`); lines
  99-150 (label to trust class, tier and bands), as the brief says.
- `inquiry_edge` (94 code, 3 tests). Old: `crates/oneiron/src/federation/grant/inquiry_terms.rs` 125-153;
  `crates/oneiron/src/federation/shared_act/membership/invitation/inquiry_edge.rs` 40-120; the rule of #9225 and
  #9318. Public: `INQUIRE_CLASS`; `GuestTermsShape<P>`; `check_inquiry_terms(&GuestTermsShape<P>, opened:
  Option<&P>) -> Result<(), &str>`; `JoinStep`; `join_step(invitation_accepted, pact_logged) -> Result<JoinStep, &str>`;
  `RecordedAnswer<S>`; `answer_for_records(statements, kept_for_asking_task_only) -> RecordedAnswer<S>`.
  NOT KEPT: the terms' own form and codec (tier ceiling, check-in mode per keep, the keep: types of
  `crates/oneiron/src/inquiry/`, outside this pack's rows); the join's seat and its receipt (People's); FIX 8745
  (a spent invitation slip stops standing: Grant's and People's).
- `guest_envelope` (111 code, 1 test). Old: `crates/oneiron/src/federation/guest.rs` 1-153. Public:
  `EnvelopeBody`, `SignaturePart`, `SignedEnvelope`; `encode_body(&EnvelopeBody) -> Result<Vec<u8>, &str>`;
  `signing_bytes(body) -> Vec<u8>`; `encode_envelope(&SignedEnvelope) -> Result<Vec<u8>, &str>`;
  `decode_envelope(bytes) -> Result<(SignedEnvelope, EnvelopeBody), &str>`; `ENVELOPE_MAX_BYTES` (64 MiB) and
  `SIGNATURE_PARTS_MAX` (8), ceilings in code on what arrives. NOT KEPT: the old scope field (now the pact) and the
  member's entity id (now the recipient's name); the caller's signer (Secret's use `sign`; the signature names its
  parts, as the design of the switch asks); MessagePack (now `postcard`).

## The first caller of each module, and what is open against OLD (the mend run)

NO VERB OF THIS BUILD CALLS THESE MODULES. Since the mend run each is `pub(crate)`: where a line above says
"Public", read "offered to the pack's own verbs". None of them is a name another pack may lean on, and no wire and
no row format of theirs is published. Each is mended WITH ITS FIRST CALLER, through the Gate, not before: the
lines below are a second reader's findings against the old code, copied with the old file and lines as that reader
gave them (not opened again in the mend run), so that the run which writes the caller starts from them.

- `pact_terms::check_narrow` and `covered`. First caller: `fed.narrow` (G52-J6). Open against OLD:
  (1) old `crates/oneiron/src/authority/slip_vault/connect_lifecycle.rs` 191-221 lets a party alter ONLY ITS OWN
  outbound half (FIX 7933); `check_narrow` takes changes on both halves within the ceiling, and Grant's fold consumes
  both. Owed: the narrowing is bound to the proved party's outbound half and leaves the other half alone; the pack's
  duplicate rule goes when Grant holds it. (2) the old narrowing compares sets axis by axis
  (`crates/oneiron-authority/src/federation/pact_scope.rs` 122, 212-215); `covered` scans every share of the ceiling
  for every requested share: quadratic for each half, up to 4,096 by 4,096 at `SHARES_MAX`. Owed: Grant's own rule
  of cover at its scoped door, or the ceiling indexed by place.
- `pact_terms::check_rescope`. First caller: `fed.rescope` (G52-J6). The second reader named no line against it.
- The opening of terms (`body/offer.rs`, LIVE as a preparation; its signed caller is `fed.accept`, G52-J6). Open
  against OLD: old `crates/oneiron/src/authority/slip_vault/connect.rs` 273-285 checks the local party, the counted
  guest Grant and one live pact for each peer before terms open; the body keeps unsigned terms with none of these
  facts (it says so: a preparation). Owed: the three checks at Grant's real door, never in a second table of
  authority here.
- `received_place`. First callers: `fed.deliver` on the receiving side (the place of what arrived) and the entry
  that hears Grant's end of a pact (the stale mark). Open against OLD: (1) old
  `crates/oneiron/src/federation/stale.rs` 509-535, 540-573 stops reading a place as stale as soon as a live inbound
  ceiling shares it again, before any changed row arrives; `reads_stale` takes an UNPROVED boolean that no code
  derives. Owed: liveness derived from the inbound terms and the registered places in the same snapshot the Gate
  judged, and a test of a place shared again with no new delivery. (2) old
  `crates/oneiron/src/federation/foreign_world.rs` 88-105 keeps claims bound to a machine, and a machine's history,
  OUT, where a remap would lose their proof (FIX 4383); no admission and no property hold it here. Owed: that
  rule at the way in (G59), and a test that the rest still lands.
- `delivery_ledger`. First callers: `fed.deliver` (it writes what was delivered), then `fed.unsend.ask` and
  `fed.unsend.answer` (they read it; `peer_delete_admitted` is the receiver's check). Open against OLD: (1) old
  `crates/oneiron/src/federation/courtesy_scope.rs` 85-115 starts its scan at the key prefix of the pact asked
  about; `covered_records` walks every delivery handed in. Owed: a stored row keyed under its pact and a scan of
  that prefix; the filter by the recipient's copy for the scope of an ask. (2) old
  `crates/oneiron/src/federation/delivery_record.rs` 61-99 pins the digest FROM THE LANDED ROW in the same
  transaction and does not register the place of a copied inquiry answer for the stale mark; `Delivery` carries a
  digest somebody supplied and there is no landing batch. Owed: the digest made from the committed row, in the same
  batch, and no stale registration for an inquiry's copy.
- `guest_envelope`. First caller: `fed.deliver` (through the port `fed.exit`; G59, G19, G5). Open against OLD: old
  `crates/oneiron/src/federation/guest.rs` 95-106, 129-137 validates the scope and signs a pinned encoding with a
  typed member id; the port serializes a raw recipient text, an unchecked reference to the pact and an opaque
  update, under another transcript. Owed: the core's validated pact and recipient and the narrowed update as its
  forms, and ONE versioned wire agreed before anything is sent. THE SAME FOR EVERY DORMANT WIRE AND LEDGER HERE: raw
  32-byte ids stand where the contract has `PactId` and `Id`; they become the contract's before a wire or a row
  format is published.
- `unsend`. First callers: `fed.unsend.ask`, `fed.unsend.answer`, the job `fed.unsend.retry` (G59, G19, G5). Open
  against OLD: old `crates/oneiron/src/deletion/coop_delivery.rs` 542-544, 608-612, 625-636 NEVER SENDS A LEG THAT
  IS SETTLED and settles under the matching lease in one transaction with the queue's progress;
  `state_after_try` only maps a result and knows no job and no fence. Owed: the check of the settled leg, and the
  outcome, the ledger's change and Schedule's progress in one checked commit, before a retry is switched on.
- `diverged_copy_ask`. First caller: `fed.unsend.answer` (an answer that keeps a copy which diverged). Open against
  OLD (FIX 11074): old `crates/oneiron/src/inbox/outbox_ask.rs` 28-54, 86-101 opens ONE ASK FOR EACH LIVE OWNER and
  closes only the rows of its own producer; `settled_asks` takes an untyped list and filters neither. Owed: typed
  asks of this producer only, opened and closed through the core's rows for each live Owner; the one-pass set
  lookup stays.
- `inquiry_edge`. First callers: `fed.inquiry.tell`, `fed.inquiry.told` (G59). Open against OLD: old
  `crates/oneiron/src/federation/shared_act/membership/invitation/inquiry_edge.rs` 34-53, 90-113 proves the invitee
  again, apart from the spent slip, and looks up the invitee's own receipt of acceptance before a replay;
  `join_step` takes two booleans, which do not show that a retry is THE SAME join. Owed: the verified seat, the
  first receipt and the exact terms of the pact name a retry; a test through the real door.
- `relationship_label`. First caller: the read of the kind `fed.relationship`, once it is declared (`NOTES.md`).
  Open against OLD: old `crates/oneiron/src/federation/relationships.rs` 44-79, 270-286 removes the claims the read
  does not admit BEFORE it picks the winner; `resolve_member` is handed candidates it takes as filtered. Owed: only
  candidates the Gate showed this reader; old lines 99-150 stay cases for the core's circles, never a power read
  from a label.
- `person_link`. First caller: `fed.link.share` (G52-J6, G59). Open against OLD: the rule of a LINKED PAIR, written
  at `forms::LinkStateSeen::is_linked_pair` (missing or non-person ends refused on both sides, two different
  authors, both Owners' yes to this exact pair).
  The second reading of the mend run names the old lines: `crates/oneiron/src/federation/coreference.rs` 78-96,
  331-339 (both endpoints checked) and `crates/oneiron/src/note/coreference/access.rs` 30-45, 72-90 (live grants of
  two distinct authors for the exact pair). The live body checks this vault's endpoint alone, and `shares_with`
  takes a pact id it is handed, no live pact and no proof of either author.
- `unsend`, its wire. Open against OLD (the second reading of the mend run): old
  `crates/oneiron-store/src/deletion/coop_request.rs` 144-184 validates the local worlds and sorts and deduplicates
  them in ONE canonical encoding, and `coop_reply.rs` 80-104 encodes the reply likewise; the forms here
  (`unsend.rs` about 493-550) change those signed bytes and keep the old signing domains. Owed before anything is
  signed or sent: one agreed, versioned wire with typed places, and a new domain or version where the bytes differ.

## Left for the spine

- Every rule above marked NOT KEPT that reads or writes a row, calls the core, signs, or decides who may.
- `crates/oneiron/src/federation/coreference/consolidated.rs` (252, in the row of the link): the Dreamer's
  `same_as` between two consolidated proposals (FIX 8363), always proposed and never confirmed there: a writer
  of rows under the Owner's standing Grant.
- `crates/oneiron/src/note/coreference/` (429, handed over by `notes`): a linked pair of notes is readable only
  when both authors, two different people, gave it to the reader: the view's and Grant's, not a pure rule.
- `crates/oneiron/src/deletion/coop_succession.rs` (206, in the row of the ask to delete): the walk of a peer's
  change of keys; a need of the core (how a peer that changed its keys makes them known under a pact).
- `crates/oneiron/src/deletion/coop_delivery/redact.rs`, `restrict.rs`, `refresh.rs`, the execution half of
  `answer.rs` and `setting_answer.rs`: what an answer does to rows, and the re-signing of a queued try.
- FED-I9 (a delete from a peer only for a row that peer delivered under the same Grant): its rule sits in the
  DROP row `delete_authority.rs`; the spine reads it over `delivery_ledger::Delivery` under the RISKY Setting
  `fed.peer_delete.only_own_delivery`.
- FIX 4383 in `foreign_world.rs` (a guest's claim bound by a machine's signature is withheld, not remapped):
  it reads the core's claim evidence.

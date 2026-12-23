# core-vault: notes (notion 6, Vault)

cut-tests-only | ORDER | light | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used: `check_checkpoint`, `kept_time_ends`, `covers_a_prefix`, `root_way_remains`, `start_c`. A line below that names one tells how it was; the code stands in the history at 461504815.

Check after a one-line edit: 0.25 s | tests: 0.67 s | lines of Rust: 3,755
(`tools/crate_seconds.sh core-vault` on the builders' host, 5 jobs, 1 Dec 2026, the second core wave; the whole workspace checks again in 2.72 s.)

## Second core wave (1 Dec 2026): the third mend of card T23, one point per line

cw2p3-v1 | FAULT | light | Storing an act cloned the whole of it, payload included, to wrap it for the stored form (`log::append`, `log::act_row_body`, `stored::opt`). A borrowing wrapper (`stored::RowOf`) writes the same bytes.

## Second core wave (1 Dec 2026): the mend after the second reading of card T23, one point per line

cw2p2-v1 | TYPE-GAP | medium | The act's row (`log::act_row_body`, `log::read_act`, the row `append` writes) and an act held aside are kept in a stored form of their own (`stored::Act`): the frame's fields by name, `actor` left out when the act names none. A row written before the frame could name an actor reads back through the strict reader, and an act that names no actor is stored byte for byte as it was. This replaces cw2p1-v2 below for the named form; the positional copy still always writes the entry.
cw2p2-v2 | CONTRACT-GAP | light | A row written between the commit that added the field and this one, with the entry spelled out as "no actor", does not read: the strict reader takes one run of bytes for one value. Such rows exist only in a builder's scratch vaults.
cw2p2-v3 | CROSS-NOTION | light | A stored form of another crate that holds a `SignedAct` uses `#[serde(with = "core_vault::stored::Act")]` (or `stored::opt`); People's invitation row does. A list of acts in a stored form has no such form yet; none is stored today.

## Second core wave (1 Dec 2026): the frame names its actor (card T23), one point per line

cw2p1-v1 | TYPE-GAP | heavy | `ActBody::actor`: the person an act is made for when its signer is not a key of that person's own. It is under the signature and in the act's id; the frame judges nothing about it. An act that names no actor signs the bytes it always signed (`ActBody::canonical` leaves the last entry out), so no id or signature changed.
cw2p1-v2 | CONTRADICTION | medium | The field is always written in the forms an act is kept in, where the workspace's rule for a field added to a stored form says "left out when empty". An act is also copied positionally (an archive's line, the arguments of an invitee's accept), and a positional copy cannot leave an entry out and be read back. So the stored row of every act gains one entry, and a row written before this change does not read.
cw2p1-v3 | CROSS-NOTION | light | `core_rows::act::ActParts`, the seam's value of a signed act, does not carry the actor: a rule that reads only the parts is handed People's answer. A rule that must see the actor itself needs the seam changed.


## Core wave, fourth run (1 Dec 2026): points, one per line

b07v4-1 | FAULT | heavy | A proof that met a stored verdict other than `Counted -> Proved` had no move, so a refold failed with "no move". The four cases of `log::record_proof` (its doc lists them): counted and proved goes to `Proved`; counted and counting for nothing goes to counting for nothing (its own branch does not prove it); counting for nothing and proved goes to `Proved` (it was reached or did not count at the tip before its proof; in the other arrival order it is proved and stays so); counting for nothing with another word makes no move and takes the latest word. Two rows, `TRIAL[vault-15]`; one test per case in `src/tests_frame/proof.rs`.
b07v4-2 | FAULT | medium | `words::NOT_AN_END` was not in `words()`, the list the Gate's tables read. It is; the test `every_word_of_the_words_module_is_in_the_list_the_gate_reads` reads the module's source, so a word left out of the list fails.
b07v4-3 | CHOICE | light | `log::record_end_proof` takes `is_end: bool` (the Gate's fold holds `Judged::end`), not the kind's `Option<&Name>`; it had no caller outside this crate.

## Core wave, third run (1 Dec 2026): points, one per line

b07v3-1 | FAULT | heavy | Card T2, "an end that counts is proved": an end stored as `Counted` (counted at the tip, or on one branch before an arrival) had no move to `Proved`, so a refold, a concurrent append or a retry that proved it failed. The act's life now has the row `counted | prove | proved`. `log::record_end_proof(view, id, ends, v)` takes it only when the kind's rule says the kind ends a standing (`FoldRule::ends`), else it refuses with `vault.not_an_end`; `log::record_proof` keeps its signature and takes the same move for a caller that asks it for an end only. No row goes from `Proved` to `Counted` (test `t2_an_end_first_counted_is_proved_in_either_arrival_order_and_never_goes_back_to_counted`).
b07v3-2 | CONTRACT-GAP | heavy | The owner's ruling that two Owners never leave a vault without an Owner: the Gate's fold voids the later of two proved ends that would; when that end arrived first, its row was stored `Proved` and could not follow. The act's life has the row `proved | no Owner would be left | counts for nothing`, written by `log::record_no_owner_left(view, id, word)`. It is the one move out of `Proved`, and it supersedes "no move out of `Proved`" in b07v2-2 (test `the_later_of_two_proved_ends_that_would_leave_no_owner_counts_for_nothing_in_both_arrival_orders`).
b07v3-3 | SILENT | light | The vault's id is derived from its first act's id in one place, `vault_id_of_first`; the frame (`vault_id_of`) and the fold (`VaultRule`) call it.
b07v3-4 | SILENT | light | The tests that hold old fixes VA1, VA3, VA4, VA6, VA8, VA13 (Vault's share), VA14 and VA15 now name the id in their doc comment, as VA2, VA7, VA10, VA12 and VA18 did.

## Core wave, second run (1 Dec 2026): points, one per line

b07v2-1 | CONTRACT-GAP | heavy | Closes b07-4. Every row of the log is in the stored form: the signed act's row too (`log::read_act`, and `log::act_row_body` for a crate that makes the row itself) and the verdict's (`log::read_verdict`). `TRIAL[join-b07-rows]` is gone. A payload is one binary (`form::bytes`); the bytes an act is signed over and its id are unchanged (test `va7_the_act_row_is_in_the_stored_form_and_the_signed_bytes_are_unchanged`).
b07v2-2 | FAULT | heavy | A proved end (card T2) was written as an ordinary `Counted`, so a fold made again could demote it. Now it is `Verdict::Proved`, written by `log::record_proof`; `record_verdict`, `record_reached` and a second proof leave it as it is: the act's life has no move out of `Proved` (test `t2_a_counted_act_a_proved_end_had_not_seen_stays_in_the_log_as_a_proposal`).
b07v2-3 | CONTRACT-GAP | medium | Closes b07-14. Vault's own rule is `VaultRule`, a `core_rows::act::FoldRule` on `ActParts`; the root is kept by the id of its key (`VaultPart::root_key`), so `ActParts` holds no key bytes. `part::fold_act` (a whole signed act) and `VaultPart::root` (the root's public key) stay for the Gate's readers, marked `TRIAL[join-b07-9]` (test `t1_vaults_rule_reads_an_acts_parts_and_keeps_the_root_by_key_id`).
b07v2-4 | CONTRADICTION | heavy | b07-6 shown as a test: `vault_8_two_hand_overs_by_one_root_key_on_two_copies_split_the_log_today`. What the design must add is under TRIAL[vault-8] below.
b07v2-5 | SILENT | light | `end::serves` judges the end row as read (`serves(read_end(view)?.as_ref())`): a rule takes values, and `read_end` fails closed on a row that does not read.
b07v2-6 | TYPE-GAP | light | In the stored form a public key's 32 bytes and a signature's bytes are lists of numbers (`core_secret::PublicKey`, `Signature` have no `form::bytes` adapter). On the signature it leaves the signed bytes alone; on the key it would not (postcard writes a fixed array with no length and a binary with one), so that is a new version of the signed form, not an adapter.
b07v2-8 | SILENT | light | b07-11, Vault's share: `fold_frame` answers with the act's `ActParts`, verified there, so the Gate's fold checks a signature once and hands the same parts to `VaultRule` and to every notion's `FoldRule`. `part::fold_act` (the join) verifies nothing again. The frame at arrival (`log::append`) still checks it once more, in its own commit.
b07v2-9 | SILENT | light | Brief 07's "let each byte owner attest its sweep" for an erased vault has no row in table 1.4 and no name in the design: `EndState::Erased` says the ask landed, not that every copy is swept. Not built; the design needs a row (who attests, and what "confirmed erasure" reads).
b07v2-7 | CROSS-NOTION | light | The seam `core_rows::act::FoldRule::ends(kind) -> Option<Name>` (default `None`) is where a kind says which standing it ends (card T2). None of Vault's four kinds ends one, so `VaultRule` keeps the default.

Marks after the second run (`tools/list_marks.py`): resolved `TRIAL[join-b07-rows]`; added `TRIAL[join-b07-9]` (goes when the
Gate's readers of `VaultPart::root` read `root_key` and its two callers of `part::fold_act` use `VaultRule`); kept, each with
its line under "Not built as designed": vault-1, 2, 3, 4 (rows table 1.4 lacks), 5 (People's), 6 and 8 (VA-6 waits on the
design, b07v2-4), 7 (seam T5), 9 (append's answer), 11 (the kit's anchor is People's), 12 (no union in `OverLive`), 13
(co-signatures).

## Core wave, first run (1 Dec 2026): points, one per line

b07-1 | CONTRACT-GAP | heavy | Card T2 is decided: Vault's order stays (parents first, ties by act id); the Gate proves an end on `Ancestry::branch_of(end)` and judges acts with `Ancestry::reaches`/`reached_by`; `log::record_proof` and `log::record_reached` are the two new rows of step 3, table 1.4.
b07-2 | CROSS-NOTION | heavy | Which standing a kind of act ends belongs in the declaration of the kind (`core_rows::act::FoldRule`), a seam: asked of the lead. None of Vault's four kinds is an end.
b07-3 | CROSS-NOTION | medium | The owner's ruling "the holder of the root always stays": `end_spares_root` refuses (`vault.root_stays`) an end that takes standing from the root's key; the root leaves only by a hand-over (VA-6).
b07-4 | CONTRACT-GAP | heavy | (Closed by b07v2-1.) The signed act's row and the verdict's row stay positional (`TRIAL[join-b07-rows]`) until the Gate and Replica read them through `log::read_act`/`log::read_verdict`; every other row of Vault is in the stored form (`Draft::in_form`, one reader).
b07-5 | SILENT | medium | Card T4 / VA10: the order from a checkpoint equals the tail of the full order only when the covered set is a prefix of the full order (tested); an act that arrives later and sorts before covered acts needs a refold from the log. `Ancestry::covers_a_prefix` tells the Gate which case it is in; the design does not say what the Gate does on a machine that no longer holds the covered acts.
b07-6 | CONTRADICTION | heavy | `TRIAL[vault-8]` stands beside card T2: "a hand-over of the root settles by VA-6", yet the frame refuses a second act of one signer's number, so two hand-overs by one root key on two copies never meet in one log. The design must say whether the frame keeps such an act as fork evidence.
b07-7 | SILENT | light | The signed transcript of an act is the postcard bytes of `ActBody` under the purpose `vault.act_signature`; its id is rule 1 over (those bytes, the signature's postcard bytes). The design names no form for it (ARCH-0091 puts signed-transcript domains in a later stage). It is not changed.
b07-8 | TYPE-GAP | light | A checkpoint's header is no row of Vault's: it travels in Replica's image, and its postcard bytes are what roots attest. It is not changed.
b07-9 | FAULT | medium | VA4: an end row that does not read made the vault look not deleted (`end()` gave `None`). Now `read_end` and `serves` refuse (`vault.end_unreadable`) and every move of the end refuses over such a row.
b07-10 | CROSS-NOTION | medium | OWN-OPEN, Vault's share: `VaultPart::root_way_remains(kit_anchor)` (a root key stands, or the kit's anchor can appoint one); the Gate's `check_ways_remain` runs People's share only and must add this one when Vault's part changed.
b07-11 | SILENT | light | One act's signature is checked up to three times on its way (`append`'s frame, `fold_frame`, `parts`); card T2 asks for once: a verified value handed from `append` to the fold is a join with the Gate.
b07-14 | CONTRACT-GAP | medium | (Closed by b07v2-3.) Vault's own rule stays `part::fold_act(part, &SignedAct, handed)`, not `core_rows::act::FoldRule`: `ActParts` carries the signer by its key's id, and Vault's root is a key (the first act's signer becomes it). Moving onto `FoldRule` needs the root kept by key id (a join with the Gate's readers of `VaultPart::root`) or the key in `ActParts` (a seam).
b07-12 | CROSS-NOTION | medium | P-256 and passkey signatures (old `crates/oneiron-authority/src/authority/crypto.rs`) have no format in `core-secret` (format 1 is Ed25519); Secret adds a format beside it, and Vault, which verifies only through `core_secret::verify`, needs no change. The old vectors belong with that format.
b07-13 | TYPE-GAP | light | `TRIAL[vault-7]` waits on seam-T5: `Location::Vault` exists (card T5), the Store still keeps every row at a Place.

## Old fixes of brief 07, as properties

Held by a test of this crate (each test names its id in its doc comment):
- VA1: `a_checkpoints_quorum_is_met_by_distinct_eligible_roots_alone` (the quorum; `check_checkpoint`, which took a checkpoint as pinned, is gone).
- VA2: `va2_a_join_of_branches_changes_nothing_but_its_signers_number` (FIX 7908: a join grants and withdraws nothing).
- VA3: `a_replay_of_an_act_in_the_log_changes_nothing` (a replay writes nothing, so the row's first-seen stamp stays).
- VA4: `va4_a_deleted_vault_serves_nothing_and_an_unreadable_end_fails_closed`.
- VA6: `t2_every_arrival_order_of_a_small_log_gives_the_same_ends_and_the_same_reach`, `va_9_*`, `va_10_*` (an act waits for its parents, then lands, in every arrival order).
- VA7: `va7_the_same_act_is_the_same_bytes_on_every_machine_and_reads_back_whole`, `va7_the_act_row_is_in_the_stored_form_and_the_signed_bytes_are_unchanged`.
- VA8: `va8_the_same_folded_state_seals_to_the_head_and_a_moved_root_policy_seals_anew` (FIX 2795, 4882 of `crates/oneiron/src/authority/checkpoint.rs`; the trial's header has no parent link, so "every byte but the parent" is the whole header).
- VA10, Vault's share: `va10_the_order_from_a_checkpoint_of_a_prefix_is_the_tail_of_the_full_order` (with `Ancestry::covers_a_prefix`).
- VA12: `va12_an_act_writes_only_its_own_row_its_parents_heads_and_its_signers_number`.
- VA14: `the_root_is_handed_on_by_the_root_alone`, `va_11_*` (the chain back to the pin: `a_joining_machine_takes_the_first_act_only_if_it_fingerprints_to_the_pin`).
- VA15: `a_joining_machine_takes_the_first_act_only_if_it_fingerprints_to_the_pin` (a foreign first act is refused, nothing is written, the pin stays).
- VA18: `va18_an_act_names_as_many_parents_as_there_are_heads_and_a_join_keeps_every_ancestor` (FIX 8527).
- The owner's ruling on two Owners: `the_holder_of_the_root_always_stays_when_two_owners_remove_each_other`. OWN-OPEN, Vault's share: `own_open_a_root_key_or_a_way_to_appoint_one_remains_after_a_change`.

The Gate's, with a value Vault hands it: VA9 (reuse of verified results), VA11 (continue a checkpoint: `covers_a_prefix`, `Order::unresolved`), VA13 (standing at the parents: `Ancestry::branch_of`).
Not Vault's: VA5 (the host's backups and their hold), VA16 and VA17 (a request of a root change and its wait: the Gate's verb `vault.hand_root_on`; the hand-over itself is signed by the root alone), VA19, VA20, VA21 (the kit and the way back in: People's and Secret's, `TRIAL[vault-5]`).
Fallen away: VA22 (a signer-count threshold in the frame): no cap is named by the brief or the design (00-COMMON, "Every guard is a default").

## The trial build (Sun 29 Nov 2026)

Builder: Claude Opus 5.5, Sun 29 Nov 2026. Copy: `build/w1/vault/core`, crate folder `crates/vault/`.

## Built

The fixed surface of `lib.rs` (ActId, VaultId, ActBody, SignedAct, vault_id_of, PURPOSE_ACT_SIGNATURE) is unchanged. Beside it:

- **The log as rows** (`log.rs`). Tables: `vault.act` (the signed acts by act id; travels), `vault.head`, `vault.signer_seq`,
  `vault.identity` (the vault id and its first act, or the id pinned at pairing), `vault.held` (acts held aside, whole, with
  their reasons), `vault.held_wait` (what each held act waits for, keyed by the id waited for), `vault.verdict` (the fold's
  verdict per act). All but `vault.act` stay on one machine, each with its reason in `kinds()`.
  `append(view, act) -> Result<Appended, Refusal>` runs the frame's checks only: the signature verifies; parents ascending and
  once each; the vault id matches, or is absent only in a first act (kind `vault.first_act`, number 1, no parents); every act
  after the first has a parent; the signer's number is the next one AND its last act is among this act's ancestors (so one
  signer's acts fold in number order in every topological order); every parent is in the log, else the act is HELD ASIDE. A
  replay is `AlreadyInLog` with an empty batch. A second first act is refused, whatever its nonce. An act landing owes a
  `vault.retry_held` marker for every held act that waited for it; `retry` tries it again. `append_many` frames a run of acts
  against each other in one batch (the rooting commit). `pin` (a joining machine), `may_take_in` (VA-12),
  `hold_signer_not_known` and `wake_for_signer` (the Gate's half of "its signer is not known yet"), `record_verdict`.
- **The order of the fold** (`order.rs`). `fold_order(acts, covered) -> Order`: parents first, ties by the smallest act id;
  acts that cannot be placed are listed as unresolved; acts a checkpoint covers are not placed again. `Ancestry` (parents, kind
  and signer of every act held; `is_ancestor`, `concurrent`, `acts_of`) is the value the Gate hands to rules. `refold_from`
  gives the first place two orders differ.
- **Vault's kinds and part** (`part.rs`). `ACT_KINDS`: `vault.first_act`, `vault.root_handed_on`, `vault.root_appointed`,
  `vault.branches_joined` (step 3, 1.4). `VaultPart`: the root key and since which act, its succession, the fenced hand-overs,
  how the vault is rooted (owner's key, our host, not yet), each signer's number. `fold_frame` (every act, any kind) and
  `fold_act` (Vault's kinds; values handed in as `Handed { ancestry, kit_anchor }`).
- **The three starts** (`start.rs`). `start_a` (owner's key), `start_b` (our host's key), `start_c` (made, not rooted; no row,
  no act). `Chain` signs the rooting commit's other acts on the first act (number +1, parent the act before, the new vault id)
  and `rooting_batch` is Vault's share of that one commit. The nonce is handed in.
- **The checkpoint** (`checkpoint.rs`). `CheckpointHeader` (vault, heads, fingerprint of the covered set, count, fold rule,
  `QuorumPolicy` as data, fingerprint of the image), `SealedCheckpoint`, `Attestation`, `seal`, `attest`.
  `QuorumPolicy::owner_roots` (1 signature for one or two roots, 2 from three on: CHECKPOINT QUORUM = C), `our_host`
  (QUORUM-HOST-ROOT = C), `at_least`. A joining machine: `PairingPin`, `check_first_act` (the first act fingerprints to the
  pinned id), `check_checkpoint` (the pin's policy is used; a header naming another policy is refused).
- **The end of the vault** (`end.rs`): one travelling row `vault.end` and the moves ask, object, objections end, land, return,
  kept time ends.
- **Tables of step 3, 1.4** (`life.rs`): `ROOT_LIFE`, `ACT_LIFE`, `WAY_BACK_LIFE`, `END_LIFE`, and `INVARIANTS` VA-1 to VA-13.
  Every function that changes a state calls `go` first.
- **Tests**: 27, all pass. Named after invariants: va_1, va_4, va_5, va_6, va_7, va_8, va_9, va_10, va_11, va_12, va_13; and the
  late arrival, the frame's refusals, the held act, the joining machine, the three starts, the checkpoint.

## Not built as designed

- **TRIAL[vault-1]** Step 3, 1.4, "From nothing to a root": "rooted → hand the root on → rooted, new root". A state of its own
  would let the root be handed on once only (the table has no move out of it). Built: the move goes back to Rooted; the new
  root is in `VaultPart::root`.
- **TRIAL[vault-2]** The same table has the state "rooted, no root key left after a fork" and no move into it. Built: the row
  Rooted → (two hand-overs fence each other, VA-6) → no root key.
- **TRIAL[vault-3]** "One signed act in the frame": "waiting → what it needs arrives → as fold → counted; or set aside". The frame
  (Vault) and the fold (Gate) are two steps in code, so a held act goes back to Framed (or to Refused when the frame now fails).
- **TRIAL[vault-4]** That table has no row for a verdict that changes. VA-9 needs one: an act that arrives late can sit BEFORE
  acts already folded in the one total order (`refold_from` finds where), so the Gate folds again from there and a verdict may
  flip. Built: two Refold rows. Step 3 should say whether the fold is made again from that point (built for) or whether
  every rule must commute for concurrent acts (then no row is needed).
- **TRIAL[vault-5]** "The way back in" is in table 1.4 with Vault's ids VA-4, VA-5, VA-7, but DESIGN.md 3.1 says the way back
  in "is kept with People", and step 2, 3.3 gives "the recovery root; the wait of a recovery" to People's kinds. Built: the
  table as data (`WAY_BACK_LIFE`), with no move in Vault. The table and its ids belong in 1.6 (People).
- **TRIAL[vault-6]** VA-6 has two sentences that pull apart: "install neither" and "A vault keeps the first one it settled". The
  second makes two machines that settled different hand-overs disagree for good (against VA-9). Built: the identity hub's
  "None installs its successor, and all their fences stay closed": the first of the two in fold order counts as closing the
  fence (root none, state "no root key"), the other then counts for nothing. Same result in every arrival order (tested).
- **TRIAL[vault-7]** Every row carries a Place, and Scope has none for "the whole vault": a signed act belongs to no world.
  Built: the log's rows sit in a world whose id is a fixed fingerprint (`log_place`). Scope or the lead should name this place.
- **TRIAL[vault-8]** The main finding on the frame. "The signer's sequence is the next one", with its last act among the
  ancestors, means one key can never sign two concurrent acts into one log. A root key on two copies (a restore, a copied key)
  that signs two hand-overs: each machine refuses the other's (`vault.sequence_reused`), so the two logs differ for good and the
  vault is split; VA-6's "install neither" is never reached through the log (tested at the fold only). The engine keeps fork
  evidence ("sequence/fork ... safety indexes", identity hub `#checkpoints`). The design must say whether the frame keeps a
  second act of one number as fork evidence (in the log, counting for nothing) so both machines hold both.
  Second run of the core wave: the case is the test `vault_8_two_hand_overs_by_one_root_key_on_two_copies_split_the_log_today`.
  Two readings of VA-6 stand side by side: step 3's "install neither" and the formal pass's rewording "a copy keeps the first one
  it settled, and the saved alarm tells the owner (it holds per copy)". Today's frame gives the second reading's first half; it
  keeps no alarm: the refused act (`vault.sequence_reused`) leaves no row.
  What the design must add, and nothing of it is built: (0) which reading holds; (1) what the frame does with a second act of one signer's number whose
  parents are in the log: take it in as fork evidence (a row of table 1.4, "framed, a number used again | keep | counts for
  nothing"), so both copies hold both hand-overs and VA-6 fences both; or refuse it and say how the copies learn the vault is
  split; (2) what becomes of the acts each copy already counted on its own successor once the two hand-overs meet (VA-6 says
  neither successor is installed, so they would count for nothing on both copies, against the "nothing is dropped" of card T2);
  (3) whether the split, once seen, is the move "two hand-overs fence each other" into "no root key", from which only the kit's
  anchor appoints a root (VA-7); (4) under the per-copy reading, where the saved alarm lives and who reads it (the refused
  hand-over is the evidence, so it must be kept somewhere: a row of Vault's, or a receipt of the Gate's).
- **TRIAL[vault-9]** The task's `append(view, act) -> Result<Batch, Refusal>` cannot tell the Gate whether the act was framed or
  held aside (a held act must not be folded). Built: `Result<Appended, Refusal>` with `arrival` beside the `batch`.
- **vault-10, resolved by card T2 (1 Dec 2026): the Gate's two passes** Trial point "standing as the fold stood at the act's parents": the frame cannot check it; it cannot name
  People, Machine or Grant. What it gives is the `Ancestry`. VA-11 then needs no state "as at the parents": a power is live for
  act X when its start is among X's ancestors and every end held here has X among its ancestors. So the Gate must hand
  People, Machine and Grant (all lean on Vault) the `Ancestry` of the WHOLE log, and each part must record the act id of every
  start and every end of a power. `core_people::PeoplePart` does not (see For the lead). Vault does this for its one power,
  the root (`root.since` must be an ancestor: `vault.not_on_root_chain`).
- **TRIAL[vault-11]** The appointment of a root is Vault's kind, but the one who may sign it, the anchor in the owner's printed
  kit, is People's (the recovery root). Built: the anchor key is handed in (`Handed::kit_anchor`).
- **TRIAL[vault-12]** `core_store::OverLive` has no value for an append-only log ("keep both"). Built: `Live` for the acts, with
  the rule that an act an image holds and the live log lacks comes in through `append`, never as a raw row (VA-8).
- **TRIAL[vault-13]** The fixed `ActBody`/`SignedAct` has one signature. The engine's frame has co-signatures (a quorum of roots,
  an owner's cosign), and the identity hub has two signatures per root attestation (8 Oct 2026 ruling: hash-based and
  classical). Neither fits the fixed frame. Built: one signature; checkpoint attestations are a list beside the header.
- **vault-14, resolved by card T2 (1 Dec 2026)** Today's fold picks revocations of People's kinds before other ready acts (`fold_schedule.rs:35`). The frame
  cannot name People's kinds. Under VA-11 a concurrent revocation already wins, so the priority is not needed. Built: ties by
  act id only. If step 4 keeps the priority, it comes in as data (kinds that go first), declared by People.
- **TRIAL[vault-15]** Step 3, table 1.4 has, for a proof, only `framed | prove | proved or counts for nothing` and (card T2)
  `counted | prove | proved`, and no move out of `proved`. Built: `counted | prove | counts for nothing`, `counts for nothing |
  prove | proved` (the proof holds whichever branch wins, so the stored row follows it in either arrival order), and the owner's
  ruling's `proved | no Owner would be left | counts for nothing`. Goes when the design's table carries these rows.
- Trial point "a first act with `vault: None` and the vault id as its fingerprint": it works for all three starts (tested). The
  fixed body has no nonce, so VA-1's nonce is in the first act's payload (`FirstAct { nonce, rooted_by }`); how the vault is
  rooted is in it too, so starts A and B with the same key and nonce still make two vaults. Start C has no first act until it is
  rooted, then it is A or B; the other notions' batch acts follow on the same chain and name the new id.
- Trial point "what held aside needs as data": the act whole; each reason (missing parents by id, the first act not here, the
  signer not known, by key); an index from the id waited for to the held act, so a landing act owes a retry by marker; when it
  was held is the row's stamp. Not built, the design is silent: who sent it (to ask that machine for the missing parents; that
  is Replica's), a bound on how many acts one sender may have held, and an end for an act whose parent never arrives (today's
  fold calls such ancestry invalid at the end of a pass).
- Things in table 1.4 that belong above Vault: the way back in (People, TRIAL[vault-5]); in "From nothing to a root", the
  first person's binding, the profile, the default Grants and the Setting batch (People, Machine, Grant, Setting; Vault gives
  the chain); "the owner's first key" (People's two acts; Vault only moves its state when the Gate says they counted:
  `owner_key_enrolled`); in the end of the vault, who may ask and object (Grant, an Owner), the wait (a Setting, then a due row
  of the Schedule, written by the Gate from `VaultEnd::wait_ends`), what is known of other copies (the Gate, ME-11), the erase
  of bytes (Memory, Store, Replica, Secret).

## Open questions and choices marked

`OPEN[C-06]` (VA-2), `CHOICE[C7]` (step 2 choice 16), `CHOICE[C24]` (17), `CHOICE[C49]` (35). Choice 18 (C8) is Secret's;
choice 19 (C25, the check of VA-3) is the Gate's and is not built here.

## Invariants not tested here

- VA-2 (an Owner always): the Owner is Grant's and People's (GR-5); Vault holds none. C-06 is his.
- VA-3 (a way to own and a way to open remain): a check the Gate runs in the commit of a change of keys; it is no rule of the fold.
- VA-10, first sentence (folded in the commit that stores it): only the Gate joins the append batch, the fold and the verdict in
  one commit. Tested here: a held act is not in the log and gives nothing.
- VA-4, VA-5, VA-7 are tested only as far as Vault's tables and kinds go (no fall-back row; a cancel is an end; no appointment
  on our host's root, none but by the kit's anchor). Their moves are People's.
- VA-8, second half (only the newest key store opens): Secret's.
- VA-9 across two real machines through `receive`: tested here with two stores in one process.

## Lifted

Nothing was copied. Read as the specification: the frame's shape checks
(`crates/oneiron-authority/src/authority/log_entry_op.rs:263-409`: genesis has no vault id and no parents; duplicate parents
refused), the fold scheduler (`crates/oneiron/src/authority/fold_schedule.rs`: next ready act by id, a waiting act woken when a
parent lands), the checkpoint image's head comment (`crates/oneiron/src/authority/checkpoint_image/mod.rs:1-36`).

## For the lead

- `core_people::PeoplePart` (fixed) keeps `key → person` and `person → standing` without the act that started or ended each.
  VA-11 cannot be judged from it. It needs the act id of every binding, enrolment, revocation and putting out, and its
  standing check needs `core_vault::Ancestry` handed in. The same holds for Grant's and Machine's parts.
- Secret (row 4) and Setting (row 9, which does not lean on Vault) keep rules of their own kinds of signed act but cannot name
  `SignedAct`. The Gate must hand their `fold_act` the act's id, kind, payload, signer and parents as plain values (or Setting
  gets the lean on Vault).
- The Gate's fold, in order, per act: `fold_frame`, then the standing (People, Machine, Grant, with the whole log's
  `Ancestry`), then the kind's rule, then `log::record_verdict`, all in the commit that stores the act. If an arrival changes
  the order before acts already folded (`refold_from`), fold again from there.
- At `receive`, call `log::may_take_in` first (VA-12); on a joining machine, `log::pin` at pairing.
- When People's rule counts an enrolment, apply `log::wake_for_signer` in the same commit; on a vault of start B, call
  `VaultPart::owner_key_enrolled` when the owner's own binding counts.
- A place for the whole vault in Scope (TRIAL[vault-7]); a union value in `OverLive` (TRIAL[vault-12]); co-signatures in the
  frame (TRIAL[vault-13]); fork evidence in the frame (TRIAL[vault-8]).
- Outside crates added: none.

## Size

Code 1,901 lines (`checkpoint.rs` 204, `end.rs` 127, `life.rs` 194, `log.rs` 536, `order.rs` 184, `part.rs` 287, `start.rs` 116,
`lib.rs` 253 with its 45 lines of the earlier tests); tests 697 lines (`tests_frame.rs`). Last `cargo check -p core-vault`:
0.5 s (a fresh check of the whole tree with dependencies: 8.9 s); last `cargo test -p core-vault`: 1.5 s, 27 tests in 0.45 s.

## Core wave 2, the layout of a signed act from before the actor (card T23)

check_s: 0.22 | test_s: 0.60 | rust_lines: 3650 (from `tools/crate_seconds.sh core-vault`, on the builders' host beside other builds)

`src/layout_before_actor.rs`: `SignedAct::to_layout_before_actor` and `SignedAct::from_layout_before_actor` write and read the positional bytes a signed act had before its body could name an actor (the body's seven entries, then the signature). `core-replica` calls them for an archive's log and for a unit, so what was written before the actor reads and an act that names none keeps its bytes. An act that names an actor is not written in that layout. The stored row of an act is another form (`log::act_row_body`) and is not touched here.

vl-1 | TYPE-GAP | medium | The derived positional bytes of `SignedAct` change with every entry added to `ActBody`. Nothing outside this crate should write them: a caller that needs positional bytes asks for a named layout, and a new entry of the body brings a new pair of functions beside this one.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: a restore never rolls back who may do what; the live signed-act log stands over an image. Guard: `tests_frame::va_8_a_restore_never_rolls_back_the_log`. Break: in `src/lib.rs`, `kinds`, `act.over_live = OverLive::Live;` becomes `act.over_live = OverLive::Content;`.
- **read/write beyond grant**: A machine with no vault identity takes no arriving act in through replica receive. Guard: `tests_frame::a_vault_with_no_root_takes_nothing_in`. Break: in `src/log.rs`, `may_take_in`, `None => Err(Refusal::new(words::NOT_ROOTED, "a vault with no root is one machine: nothing arrives")),` becomes `None => Ok(()),`.
- **read/write beyond grant**: A hand-over installs the incoming root's pins only when the incoming root's own dual signature proves them for this vault. Guard: `tests_frame::root_hand_over::a_hand_over_installs_only_the_incoming_roots_own_proved_pins`. Break: in `src/part.rs`, `fold_parts`, `if !crate::pins_proved(vault, handed_on.to, &incoming.pinned) {` becomes `if false && !crate::pins_proved(vault, handed_on.to, &incoming.pinned) {`.
- **read/write beyond grant**: A root act counts only when the act that made its signer the root is among its ancestors. Guard: `tests_frame::an_act_of_the_root_counts_only_when_the_act_that_made_it_root_is_among_its_ancestors`. Break: in `src/part.rs`, `root_signs`, `if !ancestry.is_ancestor(&root.since, &ActId(act.id)) {` becomes `if false && !ancestry.is_ancestor(&root.since, &ActId(act.id)) {`.
- **read/write beyond grant**: A root with pinned keys hands over only by its own dual signature that names the incoming root's pins. Guard: `tests_frame::root_hand_over::a_pinned_root_hands_over_only_by_dual_signature_naming_the_incoming_pins`. Break: in `src/part.rs`, `fold_parts`, `if part.pins.contains_key(&root.key) && (!root_dual || incoming.is_none()) {` becomes `if false && part.pins.contains_key(&root.key) && (!root_dual || incoming.is_none()) {`.
- **read/write beyond grant**: An act's signature is judged by its signer's pins only when the pinning act is among the act's own ancestors. Guard: `tests_frame::pins_among_ancestors::an_acts_verdict_takes_its_signers_pins_from_its_own_ancestors_alone`. Break: in `src/part.rs`, `pins_among`, `let seen = self.pinned_by.get(&signer.id()).is_none_or(|by| ancestry.is_ancestor(by, act));` becomes `let seen = true;`.
- **read/write beyond grant**: At the act that binds a key, only that key's own proof over the vault and its keys pins it. Guard: `tests_frame::a_key_pins_its_own_keys_in_the_act_that_binds_it_by_its_own_proof_only`. Break: in `src/part.rs`, `pin_at_own_binding`, `if part.pins.contains_key(&key.id()) || part.root.is_some_and(|root| root.key == key.id()) || !crate::pins_proved(vault, *key, pinned) {` becomes `if part.pins.contains_key(&key.id()) || part.root.is_some_and(|root| root.key == key.id()) || false && !crate::pins_proved(vault, *key, pinned) {`.
- **read/write beyond grant**: The fold hands on an act's parts only when the act's signature counts against its signer's pins or classical key. Guard: `tests_frame::the_fold_frame_hands_on_the_parts_of_a_verified_act_only`. Break: in `src/part.rs`, `fold_frame`, `if !act.counts(part.pins_of(&act.body.signer).as_ref()) {` becomes `if false && !act.counts(part.pins_of(&act.body.signer).as_ref()) {`.
- **owner locked out**: A first act that pins a malformed lattice key is refused and pins nothing. Guard: `tests_frame::pins_in_log::a_first_act_that_pins_a_malformed_lattice_key_is_refused`. Break: in `src/lib.rs`, `own_pins`, `first.then(|| self.read::<part::PinnedFirstAct>()).flatten().map(|pinned| pinned.pins.with(self.body.signer)).filter(SignerKeys::well_formed)` becomes `first.then(|| self.read::<part::PinnedFirstAct>()).flatten().map(|pinned| pinned.pins.with(self.body.signer))`.
- **owner locked out**: A vault that already has its first act refuses a second first act. Guard: `tests_frame::a_vault_that_has_its_first_act_refuses_a_second_first_act`. Break: in `src/log.rs`, `frame`, `Some(Identity { first: Some(_), .. }) => { Err(Refusal::new(words::SECOND_FIRST_ACT, "this vault already has its first act")) }` becomes `Some(Identity { first: Some(_), .. }) => Ok(None),`.
- **owner locked out**: the later of two proved ends that would leave the vault with no Owner is demoted from Proved to counting for nothing, in either arrival order. Guard: `fold::old_powers::tests::concurrent_mutual_owner_take_backs_and_role_power_change_match_in_all_act_id_orders` (in `core-gate-read`). Break: in `src/log.rs`, `record_no_owner_left`, `Some(Verdict::Proved) => (ActState::Proved, ActMove::NoOwnerLeft),` becomes `Some(Verdict::Proved) => return Ok(Batch::new()),`.

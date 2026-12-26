# core-people: notes of the builder

cut-tests-only | ORDER | light | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used: `too_late`, `AcceptInviteArgs`, `reset_passkeys`, `switch_back_to_sign_in`, `invitation_spent`, `erasure_reach`, `first_owner_key_hosted`, `first_owner_key_hosted_with_kit`. A line below that names one tells how it was; the code stands in the history at 461504815.

The fan-out, 2 Dec 2026: check 0.40 s | tests 0.82 s | 7,372 lines of Rust (`RUNS=3 JOBS=5 tools/crate_seconds.sh`, on the builders' host, other builders on the machine, Wed 2 Dec 2026). `PersonId`, `PersonKind` and `InvitationId` are defined in `core-decls` (`people`), where a pack's body names them in the input of `people.invite`; this crate names them again at the same paths and gained the dependency on `core-decls`. No rule changed.

check 0.51 s | tests 3.67 s | 7,382 lines of Rust

(`tools/crate_seconds.sh core-people`, 5 jobs, on the builders' host, Wed 2 Dec 2026, with other builds running beside it: seconds of `cargo check -p core-people`
after a warm one-line edit, seconds of `cargo test -p core-people`, lines of Rust.)

## The fan-out, the mend run: an owning act on an Owner counts only from an Owner

Where this section and a later one differ, this one holds. Fixed form: `id | kind | weight | one line`.

- fo-p3-1 | FAULT | heavy | The rule of the section below asked the GRADE of the signer's proof alone. A key's grade is written once, at its enrolment, and Grant's take-back of the Owner's role removes no key: a former Owner made an Admin put an Owner out, and removed a key of theirs, with the old key (fo-p1-3 named it and left it to the Gate). Mended in People's fold: `Handed::signer_is_owner` is Grant's answer for the signer at the act's own parents, and both owning acts ask one question, `acts::signs_as_an_owner`: that answer AND a proof of owner grade. The twin by keys no longer reads the roster's record itself. Two tests at People's edge, which failed first.
- fo-p3-2 | CROSS-NOTION | heavy | `Handed::signer_is_owner` is an `Option` (`TRIAL[fo-c-people-2]`): the Gate's fold does not fill it yet, and `None` keeps the rule of the grade alone, so through the Gate the former Owner's door is open until one line of `fold_people` hands the answer. The test `a_former_owner_made_an_admin_reaches_no_owner_with_the_old_owner_key` in the Gate's read crate is ignored with that reason and passes with the line. When it is in: the field is a `bool` and `Handed::new` gives `false`.
- fo-p3-3 | FAULT | heavy | An end is proved on its own branch and its signer picks the parents: a removal signed at parents from before the give that made its person an Owner is proved where they are a member, and landed on the Owner; `fold_proved_end` judged no signer. People's half: `fold_proved_end` reads the values it is handed and judges a removal again where `person_is_owner` is Grant's answer of the state the end lands on (`acts::proved_as_an_owner`: the signer was an Owner, and the roster's record of the signing key is of owner grade whatever its state). With the strictest values nothing is asked, so the Gate's call of today is unchanged. One test, which failed first.
- fo-p3-4 | ORDER | heavy | The Gate's half of fo-p3-3 is not People's to build and is filed for the holder of the Gate's fold. Judging the removal where it lands is NOT enough alone: Vault's order breaks ties by act id, so whether the fold meets the give before the removal hangs on the two ids (run with new keys: the removal counted for nothing in 1 of 6 runs). The fold has to leave such a removal out of a first pass, read who is an Owner without it, and only then land it or count it for nothing. The test `a_put_out_signed_at_parents_from_before_the_give_reaches_no_owner_in_both_arrival_orders` in the Gate's read crate is ignored with its reason and shows the door when run. Its twin by keys is beside it: a removal of the first key an Owner held as a member, signed at parents from before the give, reaches their recovery root and their owner key (`a_key_removal_signed_at_parents_from_before_the_give_reaches_no_key_of_an_owner_in_both_arrival_orders`); `fold_proved_end` does not judge a key's removal again, and the Gate's first pass has to decide it.
- fo-p3-5 | CONTRACT-GAP | medium | The safe side decides a true race the same way as a back-dated act (the fold cannot tell them apart): a removal of a member by a holder of the power to remove, and of the same moment a give of the Owner's role to that member, ends with the Owner in and the removal counting for nothing. Whether a holder of that power who is no Owner may ever reach an Owner waits for the owner (fo-p1-4).

## The fan-out: an Owner is put out, and an Owner's key removed for them, only with an owner key

Where this section and a later one differ, this one holds. Fixed form: `id | kind | weight | one line`.

- fo-p1-1 | FAULT | heavy | For a removal of a person the fold asked one thing of its signer, the power to remove (the default roles give it to an Admin and a Deputy); `Handed::person_is_owner` was handed and never read, and no grade of proof was asked. A member's device key, a passkey, or the word of a machine for a signed-in holder of the power put a co-Owner out on every machine, for good. Mended in `acts::put_out`: a removal of an Owner counts only from a signer that People's one answer proves at owner grade (`whom_signer_proves`, read of the part as it stands through `SignerSeen::as_folded`): a bound owner key that is not limited, the kit, or on our host the first Owner's own sign-in while the vault holds no owner key (PE-7). Tests in `tests/owner_put_out.rs`: three failed first; a fourth holds card T2 for a proved put-out beside the removal of its signer's key.
- fo-p1-2 | FAULT | medium | The twin, by keys. Another person's removal of a key asked for an owner key only when the key removed was of owner grade (PE-11). An Owner who came in as a member holds keys bound when they were no Owner, of no owner grade: the power to remove took every one, and the Owner stood in the vault with no key (nobody enrols a first key twice: the roster remembers). `acts::key_removed` reads `Handed::person_is_owner` in that branch now. One test, which failed first.
- fo-p1-3 | CROSS-NOTION | medium | People asks the GRADE of the proof. That the signer is an Owner still, as the act knew the Grants, is Grant's and is not handed: `Handed::power` says only that the signer holds the power to remove. A person whose Owner's role was taken back keeps keys of owner grade (they are removed with a put-out, not with a take-back of the role), and with the power to remove still reaches an Owner. One line of the Gate's fold closes it (filed with the lead); not People's to judge.
- fo-p1-4 | CONTRACT-GAP | light | Not decided here, both wait for the owner: whether a put-out is final (no row of `PERSON_LIFE` leads out of "out"), and whether a holder of the power to remove who is no Owner may ever reach an Owner. Built: the safe side of both.
- fo-p1-5 | TABLE-GAP | light | The rule has no id of its own in `INVARIANTS`: it is PE-11's reach from an Owner's key to the Owner. When it is ruled, it is one line there and one `keeps` on the row In to Out of `PERSON_LIFE`.
- fo-p2-1 | CROSS-NOTION | heavy | Scope's `Mover::erased` (a line of a roster that says a person was erased from the vault). People's answer today is `PeoplePart::erased_before`: a put-out of the person is among the acts the line was written after. It is too wide to be handed alone, and too narrow: Scope's rule for such a line asks nothing else of its mover, so with this answer any signer who is in erases from every roster the lines of anyone who was ever put out, also of one who only left (PE-2); and an erase of a person who is still in signs no act of People's, so the answer is false for the erase's own lines. Not mended here: what records an erase of a person in the log is a ruling of the design (filed with the lead with two options).

## Second core wave: the mend of the sixth piece after its second reading (the seventh piece)

Where this section and the next differ, this one holds. Fixed form: `id | kind | weight | one line`.

- cw2p7-1 | FAULT | medium | With `with` last, `AcceptArgs { with: Key { class: Device, signed: Some(act) } }` read as the old `AcceptInviteArgs { class: Device, signed: None }` with the act dropped (the reader of a verb's input ignores bytes left over): a decode site left on the old form took a land step for a prepare step, and the signed accept was lost with no refusal. Mended: `with` stands FIRST, so its tag meets the old form's length byte of the invitation and each form's bytes refuse as the other, both ways, for every case of `AcceptWith` (one test). The five decode sites outside this crate still move in their own commit.
- cw2p7-2 | CONTRACT-GAP | medium | OPEN DOOR, not a promise: the compare of join line D16 is skipped for the first Owner of a hosted vault, whose record binds no account (cw2p6-3). Our host's vouch that names ANY account of this machine, or none, proves them, with the Owner's grade while the vault asks for no owner key. Not mended here: how a hosted vault's first Owner binds an account and a first key is the owner's to rule. The test `d16_open_door_...` holds the door as it stands.
- cw2p7-3 | CONTRACT-GAP | light | OPEN: nothing refuses an account that another person's record already binds at the same machine, so two persons can bind one subject and the compare of D16 then passes for both. Whether one account may stand for two persons is not ruled; if not, it is one check in the fold `invitee_accepted_by_account`.
- cw2p7-4 | CROSS-NOTION | light | LEFT: `prove_invitee_by_account` is still public (cw2p6-6) and gives the same `ProvedAccountInvitee` as the vouched door, so the draft and the fold cannot tell a vouched invitee from one proved by the secret and a subject the caller named. It becomes `pub(crate)` in the commit that moves the Gate to `prove_invitee_by_vouch`: a condition of that merge.
- cw2p7-5 | TYPE-GAP | light | `Presented::SignIn` carries two vouches told apart only by the verb (a member's with no account, an invitee's), and `AcceptWith::Account` is NOT presented as `Presented::Account` (the member's form; its doc line now says so). A form of its own for the invitee's sign-in is left for the Gate's move.

## Second core wave: what People owes the join of card T23 (the sixth piece)

Where this section and the next differ, this one holds. Fixed form: `id | kind | weight | one line`.

- cw2p6-1 | CONTRACT-GAP | heavy | Join line D16: our host's vouch for a sign-in named no account, so a sign-in to another account of the same machine, vouched for the same person, proved them. Built: `Presented::Account { person, subject, vouch }` over `Challenge::account_sign_in_message(person, subject)`; `prove` compares `subject` with `AccountBound::subject` and refuses with `people.other_account`. The subject is an `Id`, the value the record keeps: the two are compared as they stand, and no name a sign-in gave reaches a proof or the log.
- cw2p6-2 | CONTRACT-GAP | medium | The vouch that names no account (`Presented::SignIn`, `Challenge::sign_in_message`) is kept, because other crates build it: it proves only a person whose record binds no account at this machine, which is the first Owner. No stored row holds a vouch (it is made per call and spent with its challenge), so no old form is read anywhere. When every caller presents `Presented::Account`, `Presented::SignIn` stays the invitee's form alone.
- cw2p6-3 | TYPE-GAP | medium | The first Owner of a hosted vault binds no account on the log (start B writes none), so People cannot compare the subject of the first Owner's sign-in: which account owns a hosted vault is our host's own record. Closing it needs the first act of start B to bind an account; not built here.
- cw2p6-4 | CONTRACT-GAP | heavy | An invitee who holds no key was proved by a check the Gate kept (the vouch for a person who is in, reused for one who is not). Built: `invitee::prove_invitee_by_vouch`, our host's vouch under `PURPOSE_INVITEE_SIGN_IN_VOUCH` over `invitee_sign_in_message(challenge, invitation, person, subject)`, then the checks of `prove_invitee_by_account`. A member's vouch is never an invitee's; a vouch for another person, invitation, account or vault does not verify.
- cw2p6-5 | CONTRACT-GAP | medium | `AcceptArgs { invitation, secret, with: AcceptWith }` is the one input form of `people.accept_invite` for both proofs (`Key { class, signed }`, `Account { subject }`). It names no machine: the invitation names the one that admits it (PE-5). `AcceptInviteArgs` (the key alone) is kept until its callers move. CORRECTED by cw2p7-1: as first written here (`with` last) the two forms DID decode as each other one way.
- cw2p6-6 | CROSS-NOTION | light | `prove_invitee_by_account` stays public for its caller in the Gate; it checks the invitation and not who signed in. When that caller moves to `prove_invitee_by_vouch` it becomes private to this crate.
- cw2p6-7 | SILENT | light | How a host turns the id its sign-in gave into the account's `Id` is the host's own: People compares the `Id` and derives nothing. A host that changes that naming signs nobody in until the accounts are bound again.

## Second core wave: the fourth mend of card T23, after the third reading

Where this section and the next differ, this one holds. Fixed form: `id | kind | weight | one line`.

- cw2p4-1 | FAULT | medium | The machine that signs people in and the proved put-outs of the actor were handed by two calls; a fold that handed the machine alone gave an act and a put-out of one moment two answers, by the order of arrival. ONE call now: `SignerSeen::signing_people_in(machine, act, put_outs)`. `put_out_by` and the public fields `signs_people_in`, `actor_put_out_by` and `act` are gone: the three are one value that only that call builds. Where cw2p3-1 and cw2p2-2 below name `put_out_by`, read this call.
- cw2p4-2 | TYPE-GAP | light | An empty list of put-outs is a value the caller writes (`&[]`): the type cannot tell "none is proved" from "not looked up". The Gate hands every proved end of People's whose list names the actor.
- cw2p4-3 | FAULT | light | `held_a_key` read one end per key, the first the fold met: beside a removal of the key and a put-out of the person of one moment, an act that had seen the put-out alone still found the key held. A put-out the act had seen now ends every key of the person for it. LIMIT: it would also end a key bound after a return of the same person; no signed act moves a person from out to in today.
- cw2p5-1 | FAULT | medium | The one call that hands a machine's word took the actor's put-outs as a list the caller filtered: an empty list compiled, and an act and a put-out of one moment had two answers by the order of arrival. `SignerSeen::signing_people_in` takes the Gate's whole map of proved ends (each end's act and what it ended) and People picks the actor's put-outs; a vault with no proved end hands its empty map. Closes cw2p4-2.
- cw2p5-2 | FAULT | light | The fold of a proved end kept only the first put-out of a person it met. A second of the same moment is kept beside it (`fold_proved_end`), so `held_a_key` and the machine's word give one answer in either order of the two.
- cw2p5-3 | TYPE-GAP | light | `SignerSeen::of` took the act's body and the one call took an act's id, and nothing tied the two. `of` takes the signed act and the id is read from it; the fields of `SignerSeen` are the crate's own, so the word cannot be changed after the call.
- cw2p5-4 | CROSS-NOTION | light | LEFT: "the act names another person than this one" is spelled in three places (`whom.rs`, `acts.rs`, core-grant's `signers_own_act`). One method on `core_vault::ActBody` would hold it; that crate is not this builder's.

## Second core wave: the third mend of card T23, after the second reading of the mend

Where this section and the next differ, this one holds. Fixed form: `id | kind | weight | one line`.

- cw2p3-1 | FAULT | medium | The put-out clause read card T2's relation backwards (it refused an act that had not seen the put-out). It is the card's now: a proved put-out reaches every act the PUT-OUT had not seen, of its moment or later, and an act it had seen stays the person's. The Gate hands the act's own id with the ends (`SignerSeen::put_out_by(act, ends)`); an act's id is over its body and its signature, so People cannot compute it from the body.
- cw2p3-2 | CROSS-NOTION | medium | A put-out the account's binding itself had seen is not held against that binding (card T2: only a new give that has the end among its ancestors starts the power again). No signed act moves a person from out to in today, so only a handed end can meet this.
- cw2p3-3 | CROSS-NOTION | medium | `PeoplePart::held_a_key(person, knows)`: whether a person held a key of their own as an act knew it, from the roster's memory (the act that bound the key, the act that ended its standing), never from the keys as folded so far. Grant's rule for a new Owner reads it. A removal the act had not seen changes nothing; card T2's stricter form (the removal reaches the act) needs the proved removals handed in.
- cw2p3-4 | CONTRACT-GAP | light | NOT BUILT here: the Setting `people.sign_in_changes_risky_settings` is a name only (`whom::SIGN_IN_CHANGES_RISKY_SETTINGS`); this crate names no declarations crate, so its declaration (risky, off) is the Gate's tables'. `asks_more_than_a_sign_in` does not read it: its caller skips the call when the Setting is on.

## Second core wave: the mend of card T23 after its second reading

Fixed form: `id | kind | weight | one line`. Where this section and the next differ, this one holds.

- cw2p2-1 | FAULT | medium | A bound account ended nowhere: `PeoplePart::put_out` now removes it. The signed admission knows no move from out to in (`PERSON_LIFE`), so today only the part's own `admit` lets a person back in; the test reads that value.
- cw2p2-2 | CROSS-NOTION | medium | A put-out reaches an act a machine made for the person that had not seen it only when the put-out is held: in the part, or handed in proved by the Gate (`SignerSeen::put_out_by`). Where the fold meets the act first and nothing is handed, the act still counts: the Gate must hand its proved ends.
- cw2p2-3 | CONTRACT-GAP | medium | With no root `LinkInviteDraft::asking_account` is refused (`people.no_root`). `accept_by_account` with no act and the row fields `account_machine`, `account_subject` stay in the code and are reached by no invitation; they go, or are used, when a rooting signs the bindings it finds.
- cw2p2-4 | FAULT | medium | People's fold refuses an act signed by a key the roster holds for a person when its frame names another actor (`people.key_not_bound`).
- cw2p2-7 | TYPE-GAP | light | The invitation's row keeps its signed admission in Vault's stored form of an act (`core_vault::stored::opt`), so a row written before the frame could name an actor reads back.
- cw2p2-5 | CONTRACT-GAP | light | NOT MENDED: `AccountBound::subject` is written and read by no judgement. Both proofs compare the machine only; which account signed in is the host's word. To compare it, the caller's proof (`Presented::SignIn`) and `SignerSeen` each need the signed-in subject handed in.
- cw2p2-6 | CONTRACT-GAP | light | NOT MENDED: with no root the row's `key` field binds a key into the part and writes no roster record (`person.rs`, `part_from_rows`), unlike every signed binding.

## Second core wave (Tue 1 Dec 2026): card T23 as the owner ruled it, a member proved by a sign-in alone

Where this section and an older one differ, this one holds. Fixed form: `id | kind | weight | one line`.

- cw2p1-1 | CROSS-NOTION | heavy | PE-12 is built in full: `whom::whom_signer_proves` proves the actor an act's frame names (`core_vault::ActBody::actor`) when the signer is a machine that holds the power to sign people in and the person's record binds an account there (`AccountBound`), by an act this one had seen. The power reaches People as a value (`SignerSeen::signing_people_in`, `acts::Handed::signs_people_in`); until the Gate hands it, a machine's word proves no member.
- cw2p1-2 | CONTRACT-GAP | heavy | The account form of an accept: `LinkInviteDraft::asking_account`, `invitee::prove_invitee_by_account`, `account_accept_draft`, `accept_by_account`, and the kind `people.invitee_accepted_by_account` (signer: the machine, `signer::Signer::Machine`; the frame names the invitee). The inviter's yes to an account is a co-signature under `PURPOSE_INVITER_ADMISSION_BY_ACCOUNT`: no signed or stored form grew. The Gate's verb, its caller's proof and its sign step are not built.
- cw2p1-3 | TYPE-GAP | medium | How an actor was proved is one value, `HowProved` (own key, kit, the machine's word): `SignerProves::how` for a signed act, `proof::Proved::how` for a caller, `HowProved::says` for a receipt. `whom::asks_more_than_a_sign_in(rooting, how)` is the owner's addition as values: it refuses on a hosted vault with `people.owner_key_asked`. The Setting that moves it, `people.sign_in_changes_risky_settings` (RISKY, off), is named here and declared by Setting's catalogue; the rule that reads it belongs where a Setting's change is judged.
- cw2p1-4 | SILENT | medium | `proof::prove` for `Presented::SignIn` changed: our host's vouch proves the first Owner, or a person whose record binds an account at this machine (`people.not_signed_in_here` otherwise); it counts for owning only for the first Owner while the vault asks for no owner key. Before, it proved any person who was in.
- cw2p1-5 | CONTRACT-GAP | medium | NOT BUILT: `people.account_bound` as an act of its own (an account bound or changed outside an accept; an owning act). A next run builds it with Grant's refusal of an Owner's ownership acts by the machine's word (see core-grant's notes): until then the first Owner signs in for use only while the vault holds no owner key, as before this wave.
- cw2p1-6 | CROSS-NOTION | medium | Before a root (`person::part_from_rows`): an accept keeps the proof it binds in the person's row (fields `key`, `account_machine`, `account_subject`), never for the first person. `person::rooting_admissions` does not carry these into the rooting's signed acts: a key needs an enrolment with its possession, an account needs cw2p1-5. A vault rooted after such an accept loses that binding until it is made again.
- cw2p1-7 | FAULT | medium | Mended on a second reading: our host's word for a person who signed in (`acts::host_vouches`: a Leave, an enrolment, a removal) did not read the frame's actor; an act named for another person now counts for nothing. A key the roster ever held for a person is never taken as a machine's word.
- cw2p1-8 | SILENT | light | One account may be bound by the accepts of two invitations (no check that a subject is bound once); `acts::kit_message` does not cover the frame's actor (the authority key's signature does).
- Marks: `OPEN[T23-hosted-sign-in]` is resolved in `whom.rs` and `invitee.rs`. `TRIAL[people-11]` stays with a new sentence: `power_judged_for` gives `None` for an act a machine signs for a named actor; the Gate judges the power of the person People's answer proves.
- Meter places, as before: `whom::whom_signer_proves` (calls per judged act), `fold_act_at` (one fold of one act).

## Core wave, run 4 (Tue 1 Dec 2026): the hold's settling machine, the landing's own end, the one-key door

Where this section and an older one differ, this one holds.

- **A hold names the root machine handed in** (`acts.rs`, `way_back_held`): `Handed::root_machine` is the machine at the
  vault's root at the hold's parents (Vault's and Machine's, `None` by default). A hold whose `settles` is not that machine
  is refused (`people.hold_names_no_settler`); with `None` no hold counts. Every later check of the settler reads that id.
- **A landing's acts are bound to their own end** (`acts.rs`, `landed_by_signer`): `HoldRecord::ended_by` keeps the id of
  the hold's one end. The enrolment and each removal of a landing count only from the settling machine AND only when they
  name that end among their parents. No payload changed. `settle_hold` gives the drafts in order; the Gate signs the end
  first and gives each later act of the group the end as a parent, all in one commit.
- **VA-5 on the landed branch**: with ancestry handed (`fold_act_at`), an end "landed" that had seen a counted request
  is refused; the settler answers that request with "cancelled".
- **The one-key door is refused** (`keys::set_recovery_root`, `people.recovery_root_one_key`): a recovery root names
  both of its keys (card T24). The old form stays as `keys::set_recovery_root_unheld_anchor_for_tests`; until the Gate's
  rooting hands both keys, `start::root_self_hosted` and `start::first_owner_key_hosted` still go through it
  (`TRIAL[join-T24-anchor]`) and the root they set has no kit.
- **`acts::fold_proved_end`** for the Gate's fold (card T2): a proved removal or put-out is written without judging its
  signer again, through the one `end_key` the ordinary fold uses (the key's state, the binding, the recovery root and its
  anchor, the end's act).
- **Who erased a person, for Scope**: `PeoplePart::erased_by(person)` (the acts that put them out) and
  `PeoplePart::erased_before(person, parents, ancestry)` (Scope's `erased`: an act was written after such an act).
- Meter places: `fold_act_at` / `fold_proved_end` (one fold of one act: a stopwatch and a counter by kind), `settle_hold`
  (drafts per settlement), `whom::whom_signer_proves` (calls per judged act).

## Old-fix properties

The table under run 3 below holds every id of brief 09. The two the count did not find:
- PE14: fell away: no verification is kept and used again (no lease of a verifier exists); every proof is over a
  challenge the Gate spends once (`proof.rs`), so there is nothing to reuse.
- PE15: held by `a_passkey_reset_is_judged_on_the_signers_live_proof_in_the_commit_that_removes_them` (its doc comment
  names PE15); the all-or-none of the commit is the Gate's commit door.

## Core wave, run 3 (Tue 1 Dec 2026): the final card T24, and the second reader's findings

Where this section and the one of run 2 below differ on the way back in, this one holds.

**The way back in, as the final card T24 has it** (`acts.rs`, `keys.rs`, `signer.rs`):
- The kinds "cancelled" and "landed" are gone. `people.way_back_cancel_requested` is a REQUEST, signed by any key of the person
  or by their kit: it is kept on the hold (a set) and changes no standing, whenever it arrives. `people.way_back_ended` is the
  ONE end of a hold, `cancelled` (naming a request that counted and that the end had seen) or `landed` (its stamp at or past the
  end the hold names). Only the machine the hold names signs it (`Handed::signer_machine`), and only once; no key of a person
  signs it. `ends(kind)` says neither kind is an end of standing.
- A landing changes no key by itself. The settling machine writes the enrolment (`people.key_enrolled`, with the possession the
  hold kept) and one `people.key_removed` for each key the hold names, as acts of their own; the fold counts them from that
  machine for exactly what a landed hold names, and each removal is an end as card T2 has it. `keys::settle_hold` gives every
  act of the end, for one commit.
- No reader's clock: the end is judged by its own stamp against the end the hold names, and that end must be the hold's stamp
  plus the wait handed in (`Handed::recovery_wait`, any length). With no wait handed in, no hold counts (run 2 took the
  opener's end then).
- A recovery root names both of its public keys or its act does not read; the move refuses a missing or repeated second key
  (`people.recovery_root_one_key`). The box's key signs nothing but the opening of a hold, also as the inner signer of an
  invitation's terms, and as a caller it is for use only; the kit as a caller presents both signatures (`Presented::Kit`).
- A request and the end fold to the SAME part in every order (the request is always kept; "too late" is a value,
  `HoldRecord::too_late`, and the word `people.cancel_too_late` at the move).

**The second reader's findings on run 2 that name a file of this crate** (taken unless said):
- TAKEN: a recovery root with its second key missing (`keys.rs`); the inviter's inner signature by the box's key (`invitee.rs`,
  `co_signer`); a hosted key proves its person from the act that BOUND it, not from its enrolment (`whom.rs`,
  `PeoplePart::spoke_at`); `standing_taken` names enrolled keys that are not bound (`standing_keys_of`); a hold with no wait
  handed in; a hold with no settling machine; a landing judged against cancels by fold order (a landing no longer reads them);
  the holder's accept of an invitation that asks for its invitee's proof (`invitation::accept` refuses it); the kit as a caller
  (`proof.rs`); the baseline test of the landing now holds the signed bytes fixed and varies the reader's clock; the test of the
  two arrival orders compares the whole part and the verdicts; the passkey reset is tested as one commit; one place for "had
  this act seen that one" in this crate (`had_seen`).
- NOT TAKEN, bytes written before a change of form (two findings: the payloads of a root and of a hold, the invitation's
  row): no vault holds a row of the new form yet.
- NOT TAKEN, needs another crate: the fold as a `FoldRule` over `ActParts` (the verified kit and machine facts must come
  down as values); the admitting machine of an invitee's accept, proved in the log (`TRIAL[people-18]`); our host's identity
  apart from the custody key, with a signed actor (`TRIAL[people-11]`); the predicate "had seen" once on Vault's `Ancestry`
  for three notions; the name and default of the recovery wait kept once (a lower crate cannot read the Gate's tables: the
  Gate should read `acts::RECOVERY_WAIT` and `RECOVERY_WAIT_DEFAULT_MS`).
- NOT TAKEN, does not hold as a fault here: `person::erasure_reach` scans a view. It is a body's read, as `put_out`, `accept`
  and `invitation::waiting` are: a body gets a view and answers with a value (rule 1 of the architecture); a split would add a
  function and keep the scan.
- TAKEN in the tests: the first person's row is now compared as stored on two machines (kind, place and body the same bytes;
  the stamp is the machine's). The test named "lands in its own commit" proves the equal stamps a commit needs; the one commit
  itself is the Gate's to prove, and the name is a baseline name.

**The old-fix properties of brief 09** (PE1 to PE15 are the old engine's fixes; PE-1 to PE-13 with a hyphen are this crate's
invariants):

| old fix | held by | or why it fell away |
|---|---|---|
| PE1 | `pe_1_one_roster_for_humans_and_agents_one_record_per_person` | |
| PE2 | `an_invitees_accept_is_refused_with_its_word`, `the_fold_judges_an_invitees_accept_from_the_log_alone`, `t23_an_accept_replayed_on_another_machine_admits_nobody`, `t23_a_holder_does_not_accept_an_invitation_that_asks_for_its_invitees_proof`, `t24_the_boxs_key_gives_no_inviters_yes_as_an_inner_signer` | |
| PE3 | `the_list_of_invitations_shows_exactly_those_that_wait_and_have_not_run_out` | "at the offered roles" is Grant's rows |
| PE4 | `pe_3_a_new_key_is_an_owners_only_when_something_already_theirs_vouches` | |
| PE5 | `start_a_binds_the_first_person_to_the_owner_key_with_a_recovery_root`, `pe_13_a_key_our_host_holds_is_nobodys` | |
| PE6 | `pe_12_a_second_member_with_a_key_acts_as_herself_on_our_host` (People's share: whom the signer proves) | the actor class before hooks is the Gate's |
| PE7 | `pe_12_a_rented_nodes_sign_in_proves_nobody`, `pe_7_once_an_owner_key_was_held_a_sign_in_alone_no_longer_vouches` | |
| PE8 | `every_kind_counts_when_signed_as_signer_of_says_and_not_by_the_plain_acting_key_elsewhere` (live standing and signer per kind) | the machine profile and the Grant are Machine's and Grant's |
| PE9 | | fell away: the roster holds no peer identity and no lineage; a key is bound only by a signed act the vault folds (PE-3, PE-6) |
| PE10 | | fell away: no generated actor has generations; one record per person (PE-1) |
| PE11 | `va_4_the_way_back_in_never_falls_silently_to_a_weaker_proof` | a weaker proof is refused with its own word, not as a bad payload |
| PE12 | | NOT held as a type: `Proved` has public fields and the Gate builds one by hand (people-40) |
| PE13 | `the_first_persons_row_is_the_same_bytes_on_every_machine` | |
| PE14 | | fell away: no verification is kept and used again; every proof is over a challenge the Gate spends once |
| PE15 | `a_passkey_reset_is_judged_on_the_signers_live_proof_in_the_commit_that_removes_them` | |

**Points of run 3** (`id | kind | weight | one line`):
- people-41 | CONTRACT-GAP | heavy | The Gate's rooting hands ONE key of the recovery root. The one-key moves it calls (`keys::set_recovery_root`, `start::root_self_hosted`, `start::first_owner_key_hosted`) name a second key nobody holds, so such a root has NO kit and its one key only opens a hold (`TRIAL[join-T24-anchor]`); a vault rooted that way has no way back with no wait until its root is set again with both keys.
- people-42 | CONTRACT-GAP | heavy | The Gate's `people.start_way_back` names no settling machine: `keys::start_way_back_by_sign_in` opens nothing (`people.hold_names_no_settler`), and `keys::land_way_back` gives the end alone (`TRIAL[join-T24-settles]`). Until the Gate calls `open_hold` and `settle_hold`, no way back by sign-in works through the Gate.
- people-43 | ORDER | medium | The end "landed" counts whatever requests are among its ancestors: whether a request reached the settling machine before the end is that machine's word, as the card says of its stamps. `settle_hold` gives "cancelled" whenever a request is held, so an honest machine never lands over one it has.
- people-44 | CROSS-NOTION | medium | A request signed by a key that the landing removes is judged, like every act, against the part as folded; that it gets the same verdict in both orders against that removal is the Gate's second pass of card T2 (`stood_for`), not this rule.
- people-45 | TYPE-GAP | medium | The kit as an inner signer of an invitation's terms is refused with the box (one signature cannot show the kit); the kit invites with a key it enrols.
- people-46 | TABLE-GAP | light | `WAY_BACK_LIFE` lost run 2's row from cancelled to landed: a hold has one end. A new recovery root in an old one's place still ends the old root's key and is no kind of `ends` (people-39 stays for that half; a landing's removals are ends now).
- people-47 | SILENT | light | `Handed::signer_is_machine` and `Handed::now` are read by no rule of this crate; they stay while the Gate fills them.

**Meter places** (named, not built): `acts::fold_act_at` (seconds per folded act, refusals by word); `keys::settle_hold` (holds ended, by cancelled and landed; seconds between a hold's end and its settling); `proof::prove` and `invitee::prove_invitee` (proofs made and refused, by kind); `whom::whom_signer_proves` (calls, answers "nobody"); `person::part_from_rows` (rows read at a start with no root); `invitation::waiting` (rows scanned).

## Core wave, run 2 (Tue 1 Dec 2026): cards T24, T23 and T2

The design mend of 1 Dec 2026 decided the three heavy cards of this crate. What this run built, by card:

- **T24, the vault keeps the recovery wait** (`acts.rs`, `keys.rs`, `signer.rs`; run 3 replaced the cancel and the landing
  described here, see above). A recovery root names two public keys
  (`RecoveryRootSet::anchor`): the authority key, which the recovery box also holds, and a second key made from the kit's seed
  alone. An act of the authority key with the second key's signature after its payload is the KIT's (`kit_message`,
  `kit_add_second`, `kit_second_verifies`): it signs as an owner key and lands at once. The authority key ALONE is the BOX's
  release: it opens a hold (`people.way_back_held`) and every other act of it is refused (`people.box_opens_a_hold_only`), in one
  place, at the head of the fold. A hold names the machine that settles it and its end, which must be its stamp plus the wait in
  force at its parents (`Handed::recovery_wait`; refused `people.wait_not_in_force`). The landing counts only from that machine
  (`Handed::signer_machine`), only with a stamp past the end, and only with no cancel among its ancestors (`fold_act_at` takes the
  ancestry). A cancel the settling machine had not seen changes nothing; a cancel it had seen is final. The fold no longer reads
  the reader's clock, so every machine gives the same verdict in every arrival order. The signers `Kit` and `Box` replace
  `RecoveryRoot` in `signer::Signer`. `keys::open_hold` and `keys::set_recovery_root_keys` are the new moves.
- **T23, one door** (`whom.rs`). `whom_signer_proves(part, rooting, &SignerSeen) -> Option<SignerProves>` is the one answer to
  "whom does this signer prove, at these parents", over keys: a key bound to a person who is in, standing at the parents; the
  kit; our host's key for the first Owner's own sign-in while the vault holds no owner key (PE-7). Everything else proves nobody:
  the box's key, a key enrolled on our host's word and not yet bound (PE-6), a machine that is not our host. The type has room
  for the hosted sign-in (`ProvedBy::HostedSignIn`, `OPEN[T23-hosted-sign-in]`), which nothing constructs. An invitation made by
  a link records the proof it asks for (`ProofAsked::Key`).
- **T2, an end reaches every act it had not seen** (`acts.rs`, `lib.rs`). `ends(kind)` says which standing a kind ends: a key
  removal the key's, a put-out or a leave the person's, the first owner key's own binding our host's word for owning.
  `standing_taken` lists the keys an end would take, for Vault's rule that the holder of the root always stays;
  `PeoplePart::ended_since` says what an act that counted ended; `PeoplePart::stood_for` is VA-11 with T2's "proved" for a
  person's key. The two passes are the Gate's.
- **Joins.** `PeoplePart::first_admission` is the immutable proof of the first seal for Project's rooting (the act and the root
  of the rooting, written once). `person::erasure_reach` is what an erasure of a person must reach. The invitation's row is
  written in the stored form (`Draft::in_form`). `invitation::waiting` is the one list of pending invitations.

Points of this run, `id | kind | weight | one line`:

- people-25 | CONTRACT-GAP | heavy | Card T24 is judged only for a recovery root that names its second key and a hold that names its settling machine; the forms the Gate still calls (`set_recovery_root`, `start_way_back_by_sign_in`, `fold_act`, `Handed::recovery_wait = None`) keep the rule of before the card, each marked `TRIAL[join-T24-...]`, so the wait is not yet in force through the Gate.
- people-26 | CROSS-NOTION | heavy | "The box's key gives nothing" holds for Grant only when Grant reads `whom_signer_proves`; Grant's own rule still takes the authority key as the person's key.
- people-27 | CROSS-NOTION | heavy | The fold already lets our host sign a leave, an enrolment and a key removal for a person who is no Owner (`host_vouches`), and the frame does not say for whom (`TRIAL[people-11]`). This is the question card T23 put to the owner; it is neither widened nor narrowed here.
- people-28 | TYPE-GAP | medium | People's rule is not a `core_rows::act::FoldRule`: its fold verifies with the signer's key bytes and `ActParts` holds the key's id. `ends(kind)` has the trait method's signature.
- people-29 | TABLE-GAP | medium | The way back in gained one row, cancelled to landed by the settling machine's landing that had not seen the cancel (card T24); step 3's table 1.4 does not have it yet.
- people-30 | TABLE-GAP | medium | The first owner key's enrolment ends our host's word for owning at `people.human_binding`, the kind at which PE-7 turns on our host, not at `people.key_enrolled`.
- people-31 | SILENT | medium | A member whose only key was removed cannot be given a new one: a power holder vouches only for a person with no roster record at all (`TRIAL[people-6]`). No page says how such a person comes back.
- people-32 | SILENT | medium | The kit's second key shows no proof of possession when a recovery root is set: a wrong second key harms only its own person, whose kit then cannot show itself.
- people-33 | ORDER | light | A key's standing starts at its enrolment, also a hosted one that is not yet bound (`key_standing_acts`); `whom_signer_proves` answers from the part as folded, so the Gate must ask it with the part at the act's parents.
- people-34 | CONTRACT-GAP | light | `person::part_from_rows` reads Memory's entity body with the row's positional reader; Memory gives a reader over a view and an id only.
- people-36 | FAULT | heavy | Found and mended: on our host, while the account vouched, our host's OWN key could be enrolled for the first Owner and then bind itself (a binding "signed by the key it binds" was then our host's signature alone), which made a key our host holds an owner key. It is now refused at every enrolment (`require_not_hosts`, PE-13). Another key that our host makes and holds cannot be told from a person's by the fold; that is what "our host's word stands for the first Owner until the first owner key" means.
- people-37 | DOCS-DIFFER | medium | `INVARIANTS` gained PE-12 and PE-13 of card T23. PE-12 is written in the reading built here, over keys; the card's sentence also names "a machine that may sign people in", which waits for the owner.
- people-38 | CONTRACT-GAP | medium | As a caller, one signature by a recovery root's authority key (the box's release) proves its person for use only (`Strength::HostWord`, no owner grade): the data and ordinary use come back at once, as card T24 has it. The kit as a caller, with its two signatures over a challenge, has no form in `Presented`; a kit's act arrives signed.
- people-39 | TABLE-GAP | medium | A landed way back and a new recovery root in an old one's place also end keys, and neither kind is an end by card T2 (each does more than take standing away): an act of a lost key written at the same moment as the landing still counts in fold order. `ended_since` names those keys, so the Gate can hold them as ends.
- people-40 | TYPE-GAP | medium | The old fix "a proof for an Admin act is made only by the verifier" (PE12 of the brief) asks for a type nobody else can make. `Proved` has public fields and the Gate builds one by hand for an invitee; closing it is a join with the Gate's judge.
- people-35 | DOCS-DIFFER | light | The recovery wait's Setting is named `people.recovery_wait_ms` (milliseconds: 0, 1 h, 24 h, 72 h) after the Gate's reader; card T24 gives the values in hours.

Resolved in this run: `TRIAL[people-20]` (the kit and the box are told apart), `TRIAL[people-12]` (the landing is the settling
machine's signed act, judged from the log; no reader's clock), and the finding "the wait rests on the box" below. Old-fix
properties of the brief and where they are held are in the hand-in of this run.

Where a stopwatch or a counter of the engine will hang in this crate (named, not built): `acts::fold_act_at` (seconds per
folded act, acts refused by word); `proof::prove` and `invitee::prove_invitee` (proofs made and refused, by kind);
`whom::whom_signer_proves` (calls, and how often the answer is nobody); `person::part_from_rows` (rows read at a start with
no root); `invitation::waiting` (rows scanned).

---

# The trial build's notes (Sun 29 Nov 2026), kept as written

Notion 8, People: how someone is proved to be who they say. Built from DESIGN.md 3.1 and 3.2 and the lockout rows of part 5;
step 2 parts 3.3, 4.1 to 4.5, 5.1 row 8, choices 17 and 19; step 3 part 1.6 (and the way back in of 1.4).

## Built

- **The person** (`person.rs`): an entity of Memory of the declared kind `people.person` in Memory's table `memory.entity`, written
  with `entity_draft`, read with `read_entity`. The row holds the kind (human or agent), the standing (in or out), the name shown
  and whether this is the first person. Nothing of persona or profile. A machine and a contact are not persons and have no row
  here. `kinds()` gives the person and the invitation; both travel, and both have `over_live = Live` (VA-8: a restore never rolls
  back who may do what). `part_from_rows` makes People's part from the rows of one machine (start C, VA-12).
- **Step 3's tables as `Life` statics**: `PERSON_LIFE` (1.6, an invitation and a person in or out), `OWNER_KEY_LIFE` (1.6, an
  owner's key, with the hosted state between), `WAY_BACK_LIFE` (1.4, the way back in). Every function that changes one of those
  states calls `go` before it writes or folds.
- **The invitation** (`invitation.rs`): `invite`, `InviteDraft::batch`, `accept`, `decline`, `withdraw`, `run_out`, each giving a
  `Batch`. PE-5 in data: the row names the one machine that admits it (by default the one it was made on); `accept` refuses on
  another machine. PE-4: `accept` expects the row's exact version and refuses a closed or ended invitation; two accepts made from
  one view leave the second stale at the Store.
- **People's kinds of signed act** (`acts.rs`): `ACT_KINDS` (ten kinds: a person admitted, put out; a key enrolled, removed; the
  human binding; the recovery root set; the way back in held, cancelled, landed; the switch back to web sign-in), the payload type
  of each, and `fold_act(part, act, &Handed)`. A refused act leaves the part unchanged. `Handed` carries the values the Gate
  fills: the rooting (Vault), the signer's power and who is an Owner (Grant), whether the signer is a machine (Machine), this
  machine's clock. The rule checks only what is People's: who may sign which kind and what vouches for a key.
- **What vouches for a new key** (PE-3): a live key of the same person; their recovery root (the kit, no wait); our host while
  the account vouches; in start A the owner's key that roots the vault; for a person who holds no key yet, a holder of the power
  to add people (TRIAL[people-6]). Each key record says whether it is owner-grade: enrolled for an Owner (Grant's answer) and
  vouched for as PE-3 asks. A member's key never becomes an owner key by a role change.
- **The hosted fold** (PE-6): a key our host vouched for is `Enrolled` and speaks for nobody until the person's own
  `people.human_binding`, signed by that key; a binding the host signs is refused.
- **The ratchet** (PE-7): `owner_key_required()` reads the roster's memory: once an owner key was ever bound, our host enrols no
  owner key alone and a sign-in proves without owner grade. `people.sign_in_switch`, signed only by a live, unlimited owner key,
  lists the keys it saw; a key enrolled later arms the vault again.
- **The passkey's limits** (PE-10) and **only an owner key removes an owner key** (PE-11).
- **The proof of a caller** (`proof.rs`): one `prove(part, rooting, challenge, presented)` for a key (a signature over a challenge
  the Gate hands in, by a key bound to a person who is in), a sign-in vouched for by our host (our host's root key signs the
  challenge and the person), and the one owner of a vault with no root. `Proved` names the person, the kind, the strength
  (`HostWord < LimitedKey < Key`) and `owner_grade`; `at_least` and `owner_grade()` refuse a weaker proof with a word. It names
  nobody the caller acts for (DESIGN.md 3.2, A2).
- **The way back in** (`keys.rs`): by another key of theirs or by the kit, `enrol_key` signed by that key (no wait); by sign-in
  and recovery PIN, `start_way_back_by_sign_in`, signed by the recovery root's key as the box releases it: the new key's
  enrolment and the lost keys' removal wait as one hold; `cancel_way_back` by any other key of the person or the kit is final;
  `land_way_back` at `tick` after the end. Refused with `people.no_recovery_root` when there is no root: nothing weaker takes its
  place. No path takes our host's word for an owner-grade change.
- **The starts** (`start.rs`): `first_person` (the first commit's row, all three starts); `root_self_hosted` (start A: the
  admission of the rows, the owner key enrolling itself, bound in the same write, and the first recovery root, all signed by
  the owner key); `root_hosted` (start B: the admission signed by our host, no key); `first_owner_key_hosted` (our host's
  enrolment, the person's own binding and the recovery root, for one commit); start C is the first commit plus `part_from_rows`.
- **People's share of choice 19** (`check_commit`): an Owner is in (with Grant's list); one of them still has a way to own; once
  an owner key stands, a recovery root stands too (PE-8).
- `INVARIANTS`: PE-1 to PE-5 (step 3), PE-6 to PE-11 (rules of the accepted pages that step 3 names without an id), VA-4, VA-5,
  VA-7 (the way back in). `words()` (36 words), `purposes()` (5).

## The three trial points asked for

1. **"The last Owner can never be removed" (GR-5).** People cannot hold it: it knows who is in, not who is an Owner (a role is a
   Grant). The check must live in Grant's judgement and be run by the Gate in three places: (a) in the fold step of People's
   `person_put_out`, where People's rule refuses on Grant's handed answer `person_is_last_owner` (built here); (b) in the fold
   step of Grant's own acts that demote or take back the Owner role (Grant's rule, not here); (c) in the commit check, where
   `check_commit` is handed Grant's list of Owners after the commit and refuses `people.no_owner_in`. In a vault with no root
   there is no fold, so only (c) catches it. Across two branches of the log (two Owners removing each other on two machines)
   it needs the fold's order, and no accepted page says how (step 3 1.8).
2. **"One way to own the vault and one way to open it both remain" (choice 19, VA-3).** It spans three notions. People gives
   the keys, the recovery roots and the ratchet; Grant gives who is an Owner; Secret gives which wraps of the data key exist and
   whose keys open them. The Gate must be handed, in the commit of every change of keys, owners or recovery: People's part after
   the commit, Grant's list of Owners after the commit, the rooting (Vault), and Secret's custody records (the wraps). People's
   half is `check_commit` ("a way to own"). The half "a way to open" is Secret's, and joining it to People needs a value neither
   has now: which person's key or device holds which wrap (TRIAL[people-14]). The Gate must also know which commits are "a change
   of keys, owners or recovery": any that folds a People act other than an admission, a Grant act on the Owner role, or a Secret
   act on wraps.
3. **Can the fixed `PeoplePart` carry what the hosted fold needs? No.** It held only who is in and which key speaks for whom.
   The hosted fold needs to know a key that is enrolled but not yet bound, which keys were ever owner keys (the ratchet), the
   switch and the keys it saw, the recovery root of each person, the waits of a way back in, and the first person. Added as
   private fields (TRIAL[people-9]); every fixed method is kept with its meaning. Note that `keys_of` now also lists a person's
   recovery root key, which is a key of theirs (ARCH-0096 1.3).

## Not built as designed

- **TRIAL[people-1]** Step 3 writes the way back in as a table of Vault (1.4) with VA-4, VA-5, VA-7. DESIGN.md 3.1 ("it is kept
  with People") and step 2 seam 3 ("People: ... the recovery root; the wait of a recovery") give it to People. Built here, with
  those three ids in People's `INVARIANTS`. The lead must say whose ids they are, or the Vault builder lists them too.
- **TRIAL[people-2]** The task lists six kinds; the design needs four more. The wait of a way back in (held, cancelled, landed)
  is People's by step 2 seam 3. The switch back to web sign-in is "the one owner choice" (ARCH-0096 4.2), which that page says
  moves onto the Setting primitive as an owner-only key. Built as a People kind because the ratchet it turns is People's. If it
  becomes a Setting, the Gate hands its value (the keys it saw) and the kind goes.
- **TRIAL[people-3]** Table 1.6 has two rows for an owner's key (enrol; remove). Start B's first key (1.4) and ARCH-0043
  `#owner-enrol` need a state between: enrolled on our host's word, not yet bound by the person's own key. Added the state
  `Enrolled` and three rows.
- **TRIAL[people-4]** Table 1.6 has no row by which the first person comes in: the first commit writes them (1.4, first row).
  Added the row `Outside --FirstCommit--> In`.
- **TRIAL[people-5]** Table 1.6 has no row out of "out". So a person who left can never be invited back: a new invitation makes a
  new person id, a second record, against PE-1. Built as written, and the fixed `PeoplePart::admit` says "or comes back in".
  The table needs the row `out --invite--> invited` (same person id) if they may. Second pass: read again, and every accepted
  page is silent on a return (ARCH-0043 `#relationship-lifecycle`: "Leave covers access only"; `#leaving-a-company`: "A leaver
  takes their vault"; no page has "rejoin" or "invite again" for a vault). Left as built. The two readings: (a) a return keeps
  the person id: `invite` would name an existing person, the fold would take `Out` as a from-state of an accept, the old keys
  stay out (PE-9) and Grant must not bring the ended Grants back; (b) as built, a new record: one human holds two records,
  their history split across two ids. Which one is his to say.
- **TRIAL[people-6]** The design says how a key becomes an owner's (PE-3) but not how a person who is no Owner gets a first key,
  and an agent's work "rides its own proof". Built: a holder of the power to add people (Grant's answer) vouches for the first
  key of a person who holds none, with the new key's proof of possession. On our host the person's own binding still follows.
- **TRIAL[people-7]** The accept writes "the person's record, their Grants and the closed invitation, in one transaction", but the
  admission must be a signed act in a rooted vault and the invited person may hold no key. Built: the inviter signs the admission
  when the invitation is made; it travels inside the invitation's row; the named machine appends it in the accept's commit.
  Grant's judgement of the inviter's power is then made at the admission's parents (the invite), and a take-back made later
  does not have it among its ancestors, so by VA-11 it counts for nothing. Safe, but the lead should confirm this reading.
- **TRIAL[people-8]** A withdraw is a row change, not a signed act. Step 3 says a withdraw the admitting machine has not seen is
  settled by VA-11 "once the two meet"; that needs the withdraw in the log. PE-5 confines the race to one machine's accept
  against a withdraw elsewhere. If the lead wants VA-11 here, the withdraw becomes an eleventh kind.
- **TRIAL[people-9]** `PeoplePart` gained fields (see the trial points). A key record carries `owner_grade`, set at enrolment from
  Grant's answer "the person is an Owner" and the voucher; "is this an owner's proof" is then Grant's answer over
  `Proved::owner_grade` and its own rows (choice 17).
- **TRIAL[people-10]** Secret has one signature format (Ed25519). A passkey's assertion (WebAuthn) has none. A passkey is a key of
  format 1 with the class `Passkey`. Its limits are built; its confirmation by a device key or the kit, and the owner choice
  `passkey.full_owner`, are not (identity hub `#way-back-passkey-vouched`, `#way-back-passkey-full-owner`).
- **TRIAL[people-11]** The frame of a signed act (`core_vault::ActBody`) has one signer and no field for the person our host
  signed for. In start B every owner act is signed by our host's key on the owner's sign-in, so the act does not say whose act it
  is. People's payloads name the person they are about; Grant's judgement of power needs the person our host stood for, and
  the Gate must carry it beside the act. The frame or each kind needs that field.
- **TRIAL[people-12]** Step 3 says the wait ends "the core, at `tick`, from the Schedule", writing the enrolment and the removals,
  but names no act. In a rooted vault a change of keys must be a signed act, so the landing is a kind, `people.way_back_landed`,
  carried by a machine of the vault (or a key of the person). It counts only when the act's clock and this machine's own clock
  are past the end, as GR-7 does for a lapse. That makes this fold depend on the reader's clock, as GR-7 already does.
- **TRIAL[people-13]** The task says that once a vault has held an owner key "a sign-in alone no longer vouches". ARCH-0096 1.1
  keeps "using rides sign-in". Built: after the ratchet a sign-in still proves, for use, with `owner_grade = false`.
- **TRIAL[people-14]** "One way to open the vault remains" is Secret's (the data key's wraps). People checks only "one way to own".
- **TRIAL[people-15]** Relay mode (DESIGN.md 3.1; ARCH-0043 treats Relay like Hosted for the binding) is not one of step 2's
  three starts. Not built.
- **Not marked in code, but a finding (RESOLVED by card T24 in run 2 of the core wave, see the top):** "a recovery by sign-in holds owner-grade changes for a wait" cannot be enforced by the
  fold. The hold is signed by the recovery root's key, the same key the printed kit holds, and the kit's path has no wait. So
  the fold cannot refuse a direct enrolment by the root. The wait holds only because the recovery box keeps the root's seed
  until the wait ends (identity hub `#way-back-recovery-wait`; today's code, WAYBACK-WAIT-PLACEMENT = A). The lead and the
  owner should know that this lockout protection rests on the box, not on the core.

## Open questions and choices marked

- `CHOICE[C7]` (step 2, 16): People keeps the rule of its own kinds; the Gate folds.
- `CHOICE[C24]` (step 2, 17): "is this an owner's proof" is Grant's with People.
- `CHOICE[C25]` (step 2, 19): the commit check; `check_commit` is People's share.
- `CHOICE[C49]` (step 2, 35): three starts; the rooting is one commit.
- `CHOICE[C53]` (step 3, 6): an invitation names its one machine.
- `OPEN[C-06]`: a vault made with no Owner named; the first person is written either way.

## Invariants not tested here

- PE-4 across two machines, and a withdraw the admitting machine has not seen (VA-11): need two machines and the fold's order.
- PE-4 "in one transaction" with the person's Grants: the Gate's commit joins People's batch, the admission and Grant's rows.
- PE-5 across machines: the refusal on another machine is tested; that two machines never both admit needs two machines.
- PE-8 "in the same commit": the check is tested; that it runs in every such commit is the Gate's.
- VA-5 across branches (a cancel and a landing made apart): the fold's order must take the cancel first, as today's fold takes a
  revoke before others.
- GR-5 and VA-3: Grant's and the Gate's; People's share is tested (`the_last_owner_is_not_put_out_on_grants_answer`,
  `the_check_refuses_a_change_that_leaves_no_way_to_own`).

Every other id has a test named after it.

## Left to build

- The answer "it is me" that ends a wait early (today's code has it; step 3's table does not).
- A wait whose new key was enrolled by another path meanwhile stays waiting (its landing is refused); no row closes it.
- The rooting of a start-C vault signs admissions only for persons who are in; a person who is out stays a row only.
- One receipt and one notice for every key change (ARCH-0096 4.4): the Gate's and Check-in's.

## Lifted

Nothing. Read, not lifted: the hold's signer rule (`crates/oneiron/src/authority/recovery_hold.rs:36-80`) and the invitation's
states (`crates/oneiron-records/src/federation/shared_act/membership/invitation.rs:4-20`) in the engine clone.

## For the lead

- The Gate folds the rooting commit's acts into an EMPTY `PeoplePart`: from the rooting on, the part is the log's. The rows only
  serve to draft the rooting (`root_self_hosted(rows, ..)`, `root_hosted(rows)`).
- The Gate fills `Handed` for every People act: `rooting` (Vault), `power`, `person_is_owner`, `person_is_last_owner` (Grant, at
  the act's parents), `signer_is_machine` (Machine), `now` (this machine's clock).
- When Grant ends a person's Owner standing, the Gate appends `people.key_removed` for each of `owner_keys_of(person)`
  (TRANSFER-REVOKE = A), signed by an owner key (PE-11; on our host the owner-key-move confirm, ARCH-0043 `#owner-key-move`).
- The way back by sign-in: write a due row of Schedule at `WayBackStart::due`; open a Check-in ask to `WayBackStart::ask`; at
  `tick` call `land_way_back` and fold it signed by this machine. `people.wait_not_over` means "later", not "invalid".
- An invitation's end (`Invitation::ends_at`) needs a due row; `tick` calls `run_out`.
- The challenge of a proof is the Gate's: it makes it with a handed nonce and spends it once.
- Secret has no passkey format (TRIAL[people-10]); the frame has no "for whom our host signed" (TRIAL[people-11]).
- The fixed `admit`, `bind_key`, `unbind_key`, `put_out` are public mutators that skip every rule. Harmless while only the Gate's
  fold makes the part it judges with, but another crate can build a part by hand.
- No outside crate added.

## Size

- Code: 1,956 lines (`lib.rs` 337, `acts.rs` 785, `person.rs` 219, `invitation.rs` 223, `keys.rs` 142, `proof.rs` 156,
  `start.rs` 94). Tests: 619 lines (`tests.rs`), 23 tests, all passing.
- Last `nice -n 10 cargo check -p core-people`: 0.6 s (incremental); first check of the copy 9.1 s. Last
  `nice -n 10 cargo test -p core-people`: 1.2 s, of which the tests 0.14 s.

## Second pass (wave 6, Sun 29 Nov 2026)

Why: the walk through the Gate's four entries (`crates/gate/NOTES-WALK.md`, "the five that matter most", point 5) found that
only the Owner can ever act. Everything below is ADDED; every public name, signature and behaviour of the first pass stays
(no variant was added to an enum another crate matches on; the first pass's `invite`, `InviteDraft::batch` and `accept` work
as before). Tests: `src/tests/second.rs`.

### What was added, and for whom

1. **The proof of an invitee and the accept in one act** (`src/invitee.rs`; for walk 2.3, gate-j1-15, verbs-b-6, -7, -8).
   `invite_by_link` makes an invitation whose row holds a commitment to the link's secret (`secret_commitment`, never the
   secret), the key the invitee will hold if the inviter knows it, and the inviter's co-signed terms (`InviterAdmission`).
   `prove_invitee(view, &PresentedInvitee, &Challenge) -> Result<ProvedInvitee, Refusal>` checks: the invitation waits, was
   made by a link (`people.no_invitee_proof`), names this machine (`people.wrong_machine`, PE-5), has not run out
   (`people.invitation_ran_out`), the secret opens the commitment (`people.invitation_secret_wrong`), the key is the one it
   names (`people.not_the_invitee`), the key signs the challenge with the invitation (`people.bad_proof`); a closed one is
   `people.invitation_closed`. The accept is ONE act, the new kind `people.invitee_accepted`, signed by the invitee's new key:
   the person is admitted and that key bound in the same act. Its rule (`acts.rs`, `invitee_accepted`) judges it from the log
   alone: the terms are this vault's, the co-signature verifies and is by a live, unlimited key of the inviter (or by our host
   for an inviter who holds no key), Grant says the INVITER holds the power at the accept's parents, the secret opens the
   commitment, the act's signer is the key it binds, the act was signed before the end, the invitation is not spent (a second
   accept, even with the secret the first act showed, is `people.invitation_closed`), the person is not on the roster, the key
   is fresh. An Owner's first key is an owner key only when an owner key co-signed (PE-3); our host's word makes none.
2. **The choice for gate-j1-4** (TRIAL[people-17]). The inviter signs, at the invite, a SIGNATURE over the invitation's terms
   (`InvitationTerms`, under `people.inviter_admission`), not an act. Vault's frame numbers acts only (`ActBody::seq`; "the
   signer's next number"), so it holds no place in the inviter's sequence; the accepting side's act carries it as its payload.
   Why this one and not the two others: an admission signed at the accept needs the inviter present at the accept; an invite
   act appended at once would put the name shown (free text) on the log and needs a withdraw act too. This one keeps the
   label off the log, lets every machine judge the accept from the log, and judges the inviter's power at the accept's parents
   (today's code: "while its issuer still holds the power"). Tested through Vault's real frame: the inviter signs two acts in
   between; the first pass's admission is then refused `vault.sequence_reused`, the invitee's accept frames as its key's first
   act (number 1) and counts.
3. **A second person with no root** (start C; walk 2.8, gate-j1-16): not built, by the task's rule (TRIAL[people-19], below).
   What does work with no root: `prove_invitee` proves the invitee by the invitation and the accept lets them in by rows; their
   key then speaks for nobody. One passing test and one ignored test (`in_start_c_the_invitees_key_speaks_for_them`, fails
   with `people.key_not_bound`).
4. **Who must sign each kind, as data** (`src/signer.rs`; for walk 2.9, verbs-b-10). `signer_of(&kind) -> Option<SignerWanted>`
   (`None` for a kind that is not People's), with `ordinary` (the signer of the kind's ordinary path) and `counted` (every
   signer the rule can count). `Signer`: `ActingKey`, `OwnerGradeKey`, `RecoveryRoot`, `VaultRoot`, `OurHost`, `NamedKey` (a
   binding, by the key it binds), `NewKey` (the invitee's accept: no standing before the act), `Machine`. And
   `signer_for(part, &ActDraft)` reads the payload where the kind alone does not say: a rooting admission is the root's; the
   removal of a key bound as an owner key is an owner key's (PE-11). The table, by kind (ordinary first):
   `person_admitted` ActingKey, VaultRoot; `person_put_out` ActingKey, OurHost; `key_enrolled` ActingKey, RecoveryRoot,
   OurHost, VaultRoot; `key_removed` ActingKey, OwnerGradeKey, RecoveryRoot, OurHost; `human_binding` NamedKey;
   `recovery_root_set` ActingKey, RecoveryRoot; `way_back_held` RecoveryRoot; `way_back_cancelled` ActingKey, RecoveryRoot;
   `way_back_landed` Machine, ActingKey; `sign_in_switch` OwnerGradeKey; `invitee_accepted` NewKey. Tested against
   `fold_act` for every kind: each counted signer counts; where the plain acting key is not counted it is refused.
5. **Each key's start and end** (`PeoplePart::key_standing_acts`, `PeoplePart::stood_at(key, parents, &Ancestry)`, in
   Machine's form; for gate-g4-1, vault-10). `fold_act` records, for every key whose standing an act that counts started or
   ended, that act's id: the enrolment (also a hosted one, which stands as the Gate's own test had it), the invitee's accept,
   a recovery root set; the removal, a new root in the old one's place, a landed way back, the person put out. Tested on two
   branches (g4-13): a removal on one, an act signed by the key on the other.
6. **For the Gate's `Handed`**: `person_about(part, act)` (the person to ask Grant about, for every kind, the new one too) and
   `power_judged_for(part, act)` (whose power `Handed::power` gives: the signer's person, but the inviter for the invitee's
   accept). With them the Gate need not read People's payloads (gate-g4-5).
7. **The first person may be an agent** (walk 1.5, gate-g6-7): `person::first_person` takes the kind already, so no new
   function. Tested: an agent as start A's first person, bound to the root key, proved with owner grade. The gap is the
   Gate's `OpenArgs`, which names no kind (for the lead).
8. **The owner key that is also the root** (g4-14): the page has the rule, and it is not a check. ARCH-0043 `#owner-enrol`:
   "The vault's root key is the vault's custody, not the person's key: when an Owner whose key re-rooted the vault is removed,
   only that person's binding on the root ends, the root stays the vault's custody root, and only the root recovery or handoff
   act ends it" (OWNER-REVOKE-REROOT-SIGNED-BY-REMOVED = A). So nothing was added to `check_commit`; a test shows the removal
   ends the binding and the key's standing as a person's key, a way to own remains by the kit, and the key admits nobody by
   the rooting's form (TRIAL[people-21]).
9. **A person who left** (people-5): the pages are silent; left as built, note sharpened above.
10. Words (3 new: `people.invitation_secret_wrong`, `people.not_the_invitee`, `people.no_invitee_proof`; 39 in all), purposes
    (3 new: `people.invitation_secret`, `people.inviter_admission`, `people.invitee_proof`; 8 in all), `ACT_KINDS` (11).

### The calls the Gate must make

**An invitee's accept (rooted vault).**
1. Invite: make 32 random bytes `secret` and a `nonce`; `invitee::invite_by_link(&folded.people, LinkInvite { inviter, kind,
   label, machine (default: this one), now, lasts, nonce, secret, invitee_key, vault: Some(vault id) })`; sign
   `draft.terms.unwrap().message()` with `Keystore::sign(handle, invitee::PURPOSE_INVITER_ADMISSION, ..)` by the acting
   person's key (on our host, by our host's key for an inviter who holds no key). NOT `SignedAct::sign`: no number is taken.
   Then `draft.batch(&folded.people, &rooting, Some((key, signature)), place)`; commit; give `secret` back to the inviter in
   the link, never store it; write the due row of `ends_at` (`run_out` at `tick`).
2. The invitee's host asks the named machine for a challenge (`challenge_for`), makes a key, signs
   `invitee::invitee_message(&challenge, &invitation)` under `invitee::PURPOSE_INVITEE_PROOF`, and presents
   `PresentedInvitee { invitation, secret, key, signature }`. A new proof form beside `Presented` (whose variants stay).
3. The Gate: `prove_invitee(&view, &presented, &challenge)` gives `ProvedInvitee`, an actor that may only accept or decline
   that invitation; no Grant is judged for it.
4. The Gate hands back `invitee::invitee_accept_draft(&view, &proved, secret, class)` framed as the new key's FIRST act:
   `draft.body(Some(vault), proved.key, 1, <the heads, sorted>, <the authority clock>)`. The invitee's device signs it (the
   Gate does not hold that key: a prepare step and a land step, as ARCH-0043's `bind/prepare` and `bind/land`).
5. The Gate: `invitee::accept_by_invitee(&view, &proved, Some(signed), this_machine, now, place)` gives the same `Accepted`
   as the first pass's `accept`; `Step::Accept` appends `admission` as it is, folds it ahead, and commits it with the batch
   and Grant's rows of the person's role.
6. In the fold step of `people.invitee_accepted`: the Gate's check (b) of the signer's standing must let it through:
   `signer_of(&kind).unwrap().signs_before_standing()` is true (the key stands from this act). `Handed::power` = Grant's
   judgement, at the act's parents, of the power to add people for `power_judged_for(part, act)` (the inviter);
   `Handed::person_is_owner` = whether this commit makes the invitee an Owner.
7. With no root: no act; `accept_by_invitee(&view, &proved, None, ..)` and the rows.

**The way back in (walk 2.9).** Sign every People draft with the key `signer_for(&folded.people, &draft)` names:
- by sign-in and recovery PIN: `keys::start_way_back_by_sign_in(..)`; sign `start.act` with the RECOVERY ROOT's key, which the
  recovery box releases to the host (the host loads it into a keystore handle for this call), never with the acting
  device's key; fold; a due row of Schedule at `start.due`; a Check-in ask to `start.ask`;
- a cancel: `keys::cancel_way_back(part, hold)`, signed by another key of the person or by the kit (the recovery root);
- at `tick` when due: `keys::land_way_back(part, hold, now)`, signed by THIS MACHINE's key, `Handed::signer_is_machine` from
  Machine's part, `Handed::now` this machine's clock; `people.wait_not_over` means "later";
- by the printed kit (no wait): `keys::enrol_key(part, person, new_key, class, Some(possession))` and `keys::remove_key` for
  each lost key, each signed by the recovery root's key;
- a removal of an owner key: `signer_for` says `OwnerGradeKey`: sign with the executing Owner's owner key (on our host the
  owner-key-move confirm, ARCH-0043 `#owner-key-move`), even when an Admin executes.
**Each key's standing**: for a signer that is a person's key, ask `folded.people.stood_at(&signer, &act.body.parents,
&ancestry)` and drop the Gate's own `KeyStanding` for those keys; the root stays Vault's and a machine's key Machine's.

### What the design and the pages say an invited person presents (the trial point)

Nothing. Step 3, 1.6, row "accept": "the invited person, on the machine the invitation names | the person's record, their
Grants and the closed invitation, in one transaction". The accepted pages: "Owner invites others via email/userId"
(CROSS-ARCH-0008 `#use-cases`); "Vault-specific invitations. Test: a wrong, revoked or expired invite grants nothing"
(CROSS-ARCH-0024 M4.14) and "Only an accepted, vault-specific invitation does" (the same page); "the added Owner's own device
makes it and enrols it ... members hold their own keys by default" (ARCH-0043 `#owner-enrol`); "Pairing codes are 8
unambiguous characters, 1-hour TTL, hashed at rest" (ARCH-0043 `dr:E100`, for pairing, not for invitations). "A wrong ...
invite" says something presented can be wrong; no page says what it is. The form built (a secret carried by the link and a key
the invitee makes) is today's code's (FIX 8745: "an owner's invitation pairing code ... The invitee redeems it at the pairing
door with a key of their own, which binds the invitation to that key", `crates/oneiron/src/federation/shared_act/membership/invitation.rs:411-420`).

**Humans and agents alike, for an agent invitee?** The form holds: one verb, one act, one roster with one kind field; the
invitation may name the agent's key at the invite (tested). It does not hold for who holds the key: no page says who makes an
agent's key or on which machine. Secret makes keys in a machine's keystore, so the machine that runs the agent holds its key
and that machine's host can act as the agent, while for a human "the host never holds another person's owner key" (ARCH-0043
`#owner-enrol`). An agent's Grant counts only on a machine named for it (ARCH-0093 1.6), and the invitation is admitted on its
one machine (PE-5): an agent that runs elsewhere presents its proof to the named machine by a call. No page says who passes
the link to an agent.

**Can the recovery wait be enforced?** Still no, and nothing in this pass changes it (TRIAL[people-20]). `signer_of` now says
that the held start of the way back in is the recovery root's, and that the kit's enrolment, with no wait, is the recovery
root's too: the box and the printed kit hold the same root key (ARCH-0096 1.3: "one seed gives the recovery key, the owner
anchor and a distinct authority key"; the identity hub `#way-back-recovery-wait`: the box "holds the root's authority seed for
the vault's reported wait"). So the fold cannot tell the box's release from the kit and cannot refuse a direct enrolment by
the box's key: the wait holds only because the box keeps the seed until the wait ends. It would become the core's only if the
box held a key of its own, enrolled apart from the kit's, whose acts the rule counts only as a held start.

### Not built as designed (second pass)

- **TRIAL[people-16]** What an invitee presents: said by no page (above). Built: the link's 32-byte secret and the invitee's own
  key. The accept act shows the secret, as the opening of the commitment the inviter signed; the act spends the invitation, so
  the secret opens nothing more (a copy is refused `people.invitation_closed`). The commitment travels with the invitation's
  row, so the secret must be long: an 8-character code (`dr:E100`) could be found from the commitment. On our host the page
  names an account ("email/userId"): an invitee who only signs in is not built, because the accept binds a key and our host's
  word binds none (PE-6).
- **TRIAL[people-17]** The inviter's admission as a co-signed payload, not an act (the choice above). A removed inviter key
  ends the invitations it co-signed (tested: `people.no_voucher`); the invitation must be made again.
- **TRIAL[people-18]** PE-5 cannot be held by the fold: the act does not say which machine carried it. Only the named machine's
  `prove_invitee` and `accept_by_invitee` hold it.
- **TRIAL[people-19]** A second person on a vault with no root: no page says how they are proved. Step 3 1.4, row "work as one
  machine": "the first person, under the proof this base host takes for its one owner"; step 2 4.5 start C: "no standing is
  given that another machine would have to believe ('A row never proves standing')"; ARCH-0093 1.6 presumes agents act there
  ("A vault with no authority root is one machine, so its agents are named by definition") and says nothing of their proof.
  The missing sentence: "On a vault with no root, a person other than the first is proved by ___, and the rooting turns that
  into ___." The two readings: (a) a row of this machine binds a key to a person (a table that stays on one machine, written
  by the accept with the key's proof of possession, or by the one owner), `part_from_rows` reads it, `prove` works unchanged,
  and the rooting signs a `people.key_enrolled` for each such row with the root as voucher; about 60 lines here, one voucher
  more in the fold, those acts in the Gate's rooting commit; it reads against "A row never proves standing", and holds only
  because nothing travels before the rooting (VA-12) and the rooting makes each row the root's act. (b) this host's word for
  each of its users, as our host's sign-in: a proof form beside `Presented::OneMachine` that names a person; no key exists to
  carry into the rooted vault, so at the rooting each person needs a first key from a holder of the power (people-6), any
  process with the host's word acts as anyone, and Grant sees the weakest strength for everyone.
- **TRIAL[people-20]** The recovery wait rests on the box (above; marked at `Signer::RecoveryRoot`).
- **TRIAL[people-21]** The owner key that is the root (g4-14): the page's rule ends only the binding; no check is added. Its
  consequence: in start A a lost or stolen device that holds the root key keeps the root, and only Vault's hand-on or a root
  recovery ends it; People cannot.
- **TRIAL[people-22]** Found, not mended: a member's key vouches only a member's key (first pass, PE-3's reading), and once a
  person holds a key nobody else vouches for one, so an Owner added later (a member made Owner, or an invitee invited as a
  member) gets an owner key only through their own recovery root. ARCH-0043 `#owner-enrol` says "the added Owner's own device
  makes it and enrols it" but not what vouches for it.
- **TRIAL[people-23]** On our host, our host co-signs the terms for an inviter who holds no key and signed in. Built as Grant's
  power (judged for the inviter the terms name), not as an owner-grade act. ARCH-0096 1.1 counts "decide who and what may act"
  as owning, which after the ratchet rides keys; the page does not say whether an invite is that.
- **TRIAL[people-24]** `stood_at` sees only the ends folded before the act (gate-g4-13 stays; tested: on two branches the
  order decides whether the act signed by the removed key counts). And it answers for a person's keys only.

### Invariants not tested here (second pass)

- PE-5 for the invitee's accept across machines (people-18): needs two machines.
- The accept "in one transaction" with the person's Grants: the Gate's commit.

### For the lead (second pass)

- The Gate: the calls above; check (b) must let `Signer::NewKey` through; `Handed::power` for the invitee's accept is the
  inviter's; a prepare and a land step for the invitee's device to sign its accept; the host must be able to load a released
  recovery root into a keystore handle for one call.
- The Gate's `OpenArgs` names no kind for the first person (gate-g6-7); People takes one already.
- No outside crate added.

### Size (second pass)

- Code: 2,648 lines (was 1,956): `acts.rs` 907, `lib.rs` 414, `invitee.rs` 366 (new), `invitation.rs` 233, `person.rs` 219,
  `proof.rs` 156, `keys.rs` 142, `signer.rs` 116 (new), `start.rs` 95. Tests: 1,311 lines (`tests.rs` 621,
  `tests/second.rs` 690), 36 tests: 35 pass, 1 ignored (it fails for its stated reason when run).
- Last `nice -n 10 cargo check -p core-people` after a touch: 1.3 s (cargo's own time). Last `nice -n 10 cargo test -p
  core-people` after a touch: 2.8 s, of which the tests 0.9 s.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A hold counts only when it names the machine at the vault's root at its parents to settle it. Guard: `tests::hold_binding::a_hold_counts_only_when_it_names_the_root_machine_to_settle_it`. Break: in `src/acts.rs`, `way_back_held`, `if h.root_machine != Some(w.settles) {` becomes `if false && h.root_machine != Some(w.settles) {`.
- **read/write beyond grant**: A hold ends at its stamp plus the recovery wait in force at its parents, and the opener picks neither. Guard: `tests::way_back::a_hold_ends_at_its_stamp_plus_the_wait_in_force`. Break: in `src/acts.rs`, `way_back_held`, `if w.ends_at != Moment(act.body.at.0.saturating_add(wait)) {` becomes `if false && w.ends_at != Moment(act.body.at.0.saturating_add(wait)) {`.
- **read/write beyond grant**: A holder of the power to add people vouches a new key only for a person who holds no key yet. Guard: `tests::a_power_holder_vouches_for_a_new_key_only_for_a_person_with_no_key`. Break: in `src/acts.rs`, `voucher_of`, `Some(r) if holds_none && h.power == Power::Holds => Ok(Voucher::PowerHolder(r)),` becomes `Some(r) if (holds_none || true) && h.power == Power::Holds => Ok(Voucher::PowerHolder(r)),`.
- **read/write beyond grant**: A key our host holds is never enrolled for a person. Guard: `tests::way_back::pe_13_a_key_our_host_holds_is_nobodys`. Break: in `src/acts.rs`, `require_not_hosts`, `if h.rooting.is_host(key) {` becomes `if false && h.rooting.is_host(key) {`.
- **read/write beyond grant**: A recovery root names distinct authority and kit-anchor keys, never the same key twice. Guard: `tests::settled::a_recovery_root_names_a_distinct_kit_anchor_from_its_authority_key`. Break: in `src/acts.rs`, `recovery_root_set`, `if s.anchor == s.root {` becomes `if false && s.anchor == s.root {`.
- **read/write beyond grant**: A sign-in switch turns vouching back on only for the owner keys it saw. Guard: `tests::pe_7_the_switch_speaks_only_for_the_owner_keys_it_saw`. Break: in `src/acts.rs`, `sign_in_switch`, `p.sign_in_switch = Some(s.saw.into_iter().collect::<BTreeSet<_>>());` becomes `p.sign_in_switch = Some(p.roster.keys().copied().collect::<BTreeSet<_>>());`.
- **read/write beyond grant**: A way-back landing that had seen a cancel request does not land; the hold cancels instead. Guard: `tests::hold_binding::va_5_a_landing_that_had_seen_a_cancel_request_does_not_land`. Break: in `src/acts.rs`, `way_back_ended`, `if hold.requests.iter().any(|r| crate::had_seen(r, &act.body.parents, a)) {` becomes `if hold.requests.iter().any(|r| false && crate::had_seen(r, &act.body.parents, a)) {`.
- **read/write beyond grant**: An accept by account counts only from the machine the invitation names, holding the power to sign people in. Guard: `tests::sign_in::an_accept_by_account_counts_only_from_the_named_signing_machine`. Break: in `src/acts.rs`, `invitee_accepted_by_account`, `if h.signs_people_in != Some(t.machine) || act.body.actor != Some(t.person.0) || p.roster.contains_key(&act.body.signer) {` becomes `if (h.signs_people_in != Some(t.machine) && false) || act.body.actor != Some(t.person.0) || p.roster.contains_key(&act.body.signer) {`.
- **read/write beyond grant**: An invitation accept signed at or after its end admits nobody in the fold. Guard: `tests::second::pe_4_an_accept_signed_at_or_after_the_invitation_ends_counts_for_nothing`. Break: in `src/acts.rs`, `invitation_still_open`, `if act.body.at >= t.ends_at {` becomes `if false && act.body.at >= t.ends_at {`.
- **read/write beyond grant**: Our host's word vouches only for the person the act names as its actor, never for an act about another person. Guard: `tests::sign_in::our_hosts_word_for_one_person_vouches_for_no_act_about_another`. Break: in `src/acts.rs`, `host_vouches`, `h.rooting.is_host(&act.body.signer) && act.body.actor.is_none_or(|actor| actor == person.0) && (!h.person_is_owner || !p.owner_key_required())` becomes `h.rooting.is_host(&act.body.signer) && act.body.actor.is_none_or(|actor| actor == person.0 || true) && (!h.person_is_owner || !p.owner_key_required())`.
- **read/write beyond grant**: The recovery box's authority key alone only opens a way-back hold; every other People act needs the kit's second signature. Guard: `tests::way_back::the_boxs_key_alone_enrols_nothing_and_removes_nothing`. Break: in `src/acts.rs`, `fold_into`, `if *k != KIND_WAY_BACK_HELD && p.signed_by_box(&act.body) {` becomes `if false && *k != KIND_WAY_BACK_HELD && p.signed_by_box(&act.body) {`.
- **read/write beyond grant**: a binding the host signs alone is refused; only the key's own binding makes it speak. Guard: `tests::second::every_kind_counts_when_signed_as_signer_of_says_and_not_by_the_plain_acting_key_elsewhere`. Break: in `src/acts.rs`, `human_binding`, `if act.body.signer != b.key {` becomes `if false && act.body.signer != b.key {`.
- **read/write beyond grant**: a removed key never comes back; the roster remembers every key. Guard: `tests::pe_9_a_removed_key_never_comes_back`. Break: in `src/acts.rs`, `require_fresh`, `if p.roster.contains_key(key) || p.keys.contains_key(key) {` becomes `if p.keys.contains_key(key) {`.
- **read/write beyond grant**: no staff override - our host never removes a held owner key. Guard: `tests::pe_11_only_an_owner_key_removes_an_owner_key`. Break: in `src/acts.rs`, `key_removed`, `if held_owner_key {` becomes `if false && held_owner_key {`.
- **read/write beyond grant**: once an owner key was held, our host alone enrols no owner key. Guard: `tests::pe_7_once_an_owner_key_was_held_a_sign_in_alone_no_longer_vouches`. Break: in `src/acts.rs`, `voucher_of`, `return if host_vouches(p, h, act, person) {` becomes `return if true || host_vouches(p, h, act, person) {`.
- **read/write beyond grant**: An invitation is admitted only on the machine it names, on the holder-accept route. Guard: `tests::pe_5_an_invitation_is_admitted_only_on_the_machine_it_names`. Break: in `src/invitation.rs`, `accept`, `if inv.machine != this_machine {` becomes `if false && inv.machine != this_machine {`.
- **read/write beyond grant**: an invitation is never accepted after it ran out (holder-accept door). Guard: `tests::pe_4_an_invitation_is_accepted_at_most_once_and_never_after_withdraw_or_end`. Break: in `src/invitation.rs`, `accept`, `if now >= inv.ends_at {` becomes `if false && now >= inv.ends_at {`.
- **read/write beyond grant**: A recovery root's box key alone gives no inviter's yes as an inner co-signer. Guard: `tests::settled::the_box_key_alone_gives_no_inviters_yes_as_an_inner_signer`. Break: in `src/invitee.rs`, `co_signer`, `if part.recovery_root_holder(&a.key).is_some() {` becomes `if false && part.recovery_root_holder(&a.key).is_some() {`.
- **read/write beyond grant**: An invitation naming its invitee's key cannot be switched to asking for an account. Guard: `tests::sign_in::an_invitation_that_names_its_invitees_key_cannot_be_switched_to_asking_for_an_account`. Break: in `src/invitee.rs`, `asking_account`, `if proof.invitee_key.is_some() {` becomes `if false && proof.invitee_key.is_some() {`.
- **read/write beyond grant**: A restore over a live vault never rolls back person standing rows. Guard: `tests::va_8_a_restore_never_rolls_back_person_standing_rows`. Break: in `src/person.rs`, `kind_decl`, `k.over_live = OverLive::Live;` becomes `k.over_live = OverLive::Content;`.
- **read/write beyond grant**: A host vouch naming no account proves no member whose record binds an account. Guard: `tests::vouch_subject::d16_a_vouch_naming_no_account_proves_no_member_whose_record_binds_one`. Break: in `src/proof.rs`, `signed_in`, `Some(bound) if subject != Some(&bound.subject) => {` becomes `Some(bound) if subject.is_some_and(|s| Some(s) != Some(&bound.subject)) => {`.
- **read/write beyond grant**: The kit proves its owner as a caller only when both the authority key and the kit's second key sign the challenge. Guard: `tests::settled::the_kit_proves_its_owner_as_a_caller_only_with_both_signatures`. Break: in `src/proof.rs`, `prove`, `if !core_secret::verify(key, PURPOSE_CALLER_PROOF, &message, signature) || !core_secret::verify(&anchor, PURPOSE_KIT_CALLER, &message, second) {` becomes `if !core_secret::verify(key, PURPOSE_CALLER_PROOF, &message, signature) || false && !core_secret::verify(&anchor, PURPOSE_KIT_CALLER, &message, second) {`.
- **read/write beyond grant**: A key the roster ever held proves nobody when handed in as a machine's word. Guard: `tests::sign_in::mend::pe_13_a_roster_key_handed_in_as_a_machines_word_proves_nobody`. Break: in `src/whom.rs`, `whom_signer_proves`, `let (actor, word) = (seen.actor?, seen.machines_word.filter(|_| part.key_record(key).is_none())?);` becomes `let (actor, word) = (seen.actor?, seen.machines_word.filter(|_| true)?);`.
- **read/write beyond grant**: A person's own key proves nobody for an act naming another actor. Guard: `tests::sign_in::mend::t23_a_persons_key_proves_nobody_for_an_act_naming_another_actor`. Break: in `src/whom.rs`, `whom_signer_proves`, `if seen.actor.is_some_and(|actor| actor != person) {` becomes `if false && seen.actor.is_some_and(|actor| actor != person) {`.
- **owner locked out**: A commit that leaves no Owner with a way to own the vault is refused. Guard: `tests::a_commit_that_leaves_no_owner_with_a_way_to_own_is_refused`. Break: in `src/start.rs`, `check_commit`, `if !owners_in.iter().any(|o| after.has_way_to_own(o, rooting)) {` becomes `if false && !owners_in.iter().any(|o| after.has_way_to_own(o, rooting)) {`.
- **owner locked out**: once an owner key stands, a recovery root stands too, checked in the same commit (PE-8/VA-3). Guard: `fold::tests::va_3_the_commit_check_refuses_what_the_fold_counts` (in `core-gate-read`). Break: in `src/start.rs`, `check_commit`, `if after.owner_key_required() && !owners_in.iter().any(|o| after.recovery_root_of(o).is_some()) {` becomes `if false && after.owner_key_required() && !owners_in.iter().any(|o| after.recovery_root_of(o).is_some()) {`.

## Trial points audited for Wave 0 strict marks gate

- **TRIAL[join-T23-holder-accept]** `core/core-people/src/invitation.rs:219`: Gate verb `people.accept` still routes through the legacy holder-accept helper.
- **TRIAL[join-T24-ancestry]** `core/core-people/src/acts.rs:650`: Gate fold calls the no-ancestry helper until switched to `fold_act_at`.
- **TRIAL[join-T24-signer]** `core/core-people/src/signer.rs:137`: legacy pre-T24 signer list kept until `call/sign.rs` reads `signer` generically.

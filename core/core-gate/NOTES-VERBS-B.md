# core-gate, the core's own verbs part B: notes of the builder

Wave w3, Sun 29 Nov 2026. Builder: Claude Opus 5.5. Copy: `build/w3/verbs-b/core`. Files: `crates/gate/src/core_body/part_b.rs`
(the shared helpers, the words, the effects, `verbs()`, the test bed) and beside it `people.rs`, `grant.rs`, `machine.rs`,
`secret.rs`, `line.rs`, `checkin.rs`, `replica.rs`, `vault.rs`, declared as modules INSIDE `part_b.rs` (`#[path]`). In this copy only,
`core_body/mod.rs` has the line `pub mod part_b;`.

## Built

53 verbs of the core, declared in Pack's form (`core_pack::VerbDecl`: name under the notion's prefix, input and output form names,
read or write with Check-in's class and its undo, the effects it reaches, its losses, where its place is read, whom it shows to,
its power). Each body has the form `CoreVerbFn`: it decodes its arguments from `ActInput::args` (postcard), calls the lower move
with the view and values of `ActContext` and `CoreFacts`, and answers `CoreAnswer { output, batch, acts }`; `acts` are in the order
the Gate must sign, append and fold them. No body writes, signs or judges a power.

- `part_b::verbs()`, `part_b::words()` (11 words `gate.*`; join them into `crate::words::words()`), `part_b::effect_decls()` (11 unguarded effects `people.roster`, ...,
  `vault.root`; the nine guarded effects are Check-in's names, declared once by G2).
- Classes are Check-in's own (`core_checkin::classes::*`); powers are Grant's default names where one fits (`people.invite`,
  `people.remove`, `grant.give`, `grant.role.assign`, `grant.take_back`, `memory.read`, `line.billing`, `vault.delete`,
  `machine.name_agent`), else the verb's own name (only an Owner holds it, by structure).
- In a rooted vault a change of People, Grant, Machine or Vault is an `ActDraft` of the lower crate's kind; with no root, Grant's
  changes are rows by the same rule (`core_grant::rows::apply_on_one_machine`, a pass by `pass::make_pass`), and the verbs that
  exist only as signed acts refuse with `gate.needs_root`.
- Secret's custody rows (`secret.custody`, `secret.lend`, keyed by `SecretId`/`LendId`, kinds `secret.custody_record`,
  `secret.lend_record`, each put expecting the row as read) are written here from Secret's records; a take back and an erase owe
  `secret.lend_cleanup` for every lend they end.
- For G6/G7, functions beside the fixed body form (listed in `part_b.rs`'s head): `people::invite_draft`;
  `secret::{put,rotate,erase}_with_keystore`; `secret::{use,lend,reveal}_outside_body` (answer AND ticket);
  `replica::{export,import,seal_image,hand_over}_outside_body`, `replica::joined_after_signing`.
- Tests: 38 of part B (40 in the crate with the lead's 2), all pass. The declaration named `core` with part B's verbs and effects
  passes `core_pack::validate` and `core_pack::put_together` with no refusal; every class is Check-in's; each guarded effect is
  named by the verbs that reach it; the reads answer no batch; the last Owner cannot be put out (leave or remove) nor have the
  Owner Grant taken back; invite, accept, withdraw against `Store::open_in_memory()`; a removal takes back the person's Grants in
  the same batch; a give with no root lands as Grant's rows, with a root is one draft of `grant.act.give`; the Owner role only by
  `grant.make_owner`; a machine's removal drafts `machine.removed` then the take-back; a full copy needs a vault Grant; a use is
  admitted only on the value's binding and a paid one names this act's hold; a lend's bytes come only from `hand_over` against
  the Store's `ProofOfCommit` of that commit; a take back ends the open lend and owes its clean-up; an erase retires every key;
  a line opens at zero; nobody settles their own ask, an answer for another effect is refused, the Owner's answer settles once and
  owes `checkin.settled`; an Owner's mode row lands at a project, never at the vault, never for an agent's widening; the owner's
  word names this copy; the owner's export goes out of a raw snapshot with one batch; the end of the vault is asked once.

## The table

Body: **B** a `CoreVerbFn` that runs; **B-t** runs, and the Gate must run the `*_outside_body` twin to keep Secret's ticket;
**B-r** runs only with no root, refuses in a rooted vault (the Gate's two steps); **O** outside the body form (the `CoreVerbFn`
refuses with `gate.body_needs_handle`). Item: of "What a bare node can do" (DESIGN.md 3, after the table of the notions).

| Verb | Lower function wrapped | Body | Item | Guarded effect | Loss |
|---|---|---|---|---|---|
| `people.invite` | `invitation::invite`, `InviteDraft::batch` | B-r | 2 | | secret leaving |
| `people.accept` | `invitation::accept` | B-r | 2 | | secret leaving |
| `people.decline` | `invitation::decline` | B | 2 | | |
| `people.withdraw_invitation` | `invitation::withdraw` | B | 2 | | |
| `people.put_out` | `core_grant::would_leave_no_owner`, `person::put_out`, `keys::remove_key` (owner keys), Grant's take-backs | B | 2 | | owner locked out |
| `people.enrol_key` | `keys::enrol_key` | B | 1, 2 | keys or recovery change | owner locked out |
| `people.remove_key` | `keys::remove_key` | B | 2 | keys or recovery change | owner locked out |
| `people.set_recovery_root` | `keys::set_recovery_root` | B | 1 | keys or recovery change | owner locked out |
| `people.start_way_back` | `keys::start_way_back_by_sign_in` | B | 2 | keys or recovery change | owner locked out |
| `people.cancel_way_back` | `keys::cancel_way_back` | B | 2 | keys or recovery change | owner locked out |
| `people.read` | `PeoplePart::everyone_in`, `kind` | B | 2 | | |
| `grant.give` | `fold::Give` draft; `rows::apply_on_one_machine` | B | 2 | world widening (agent) | secret leaving |
| `grant.give_role` | the same, a role (never the Owner's) | B | 2 | world widening (agent) | secret leaving |
| `grant.make_owner` | the same, the Owner role at the vault | B | 2 | ownership transfer; world widening | secret leaving |
| `grant.take_back` | `fold::TakeBack` draft; `apply_on_one_machine` | B | 2 | | owner locked out |
| `grant.show` | `GrantPart::all` | B | 2 | | |
| `grant.make_pass` | `PassMake` draft; `Pass::make`, `pass::make_pass` | B | 6 | | |
| `grant.give_own_data` | `OwnDataGive` draft; `apply_on_one_machine` | B | 2, 6 | world widening (agent) | secret leaving |
| `machine.show_link` | `pairing::show_link` | B | 4 | | secret leaving |
| `machine.redeem` | `pairing::redeem` | B | 4 | | secret leaving |
| `machine.remove` | `pairing::removal_drafts` | B | 4 | | |
| `machine.pick_home` | `HomePick` draft | B | 4 | | data with no copy |
| `machine.set_residence` | `residence_within_grant`, `core_setting::set` | B | 4 | | data with no copy |
| `machine.name_agent` | `AgentNamed` draft | B | 4 | | secret leaving |
| `machine.read` | `MachinePart::everyone_in`, `class_in_force`, `home` | B | 4 | | |
| `secret.put` | `custody::put` | O | 7 | | |
| `secret.use` | `broker::admit_use` (then the Gate's `broker::place`) | B-t | 7 | | |
| `secret.use_paid` | `admit_use` with this act's hold `HeldFor::Act(act).hold_id()` | B-t | 7 | | money leaving |
| `secret.lend` | `custody::lend` (then `hand_over`) | B-t | 7 | | secret leaving |
| `secret.reveal` | `custody::reveal` (then `hand_reveal`) | B-t | 7 | | secret leaving |
| `secret.rotate` | `custody::rotate` | O | 7 | | |
| `secret.take_back` | `custody::take_back` | B | 7 | | |
| `secret.erase` | `custody::erase` | O | 7 | erase | data with no copy |
| `line.open` | `open_line` | B | 7 | | |
| `line.read` | `read_line`, `read_line_count` | B | 7 | | |
| `line.give_back` | `give_back` | B | 7 | | |
| `line.write_off` | `write_off` | B | 7 | | |
| `line.move_issuer` | `move_issuer` | B | 7 | | |
| `checkin.answer` | `core_checkin::answer` (with `may_answer`, `read_mode_rows`) | B | 6 | | |
| `checkin.let_go` | `on_due`, once the asker's cutoff has come | B | 6 | | |
| `checkin.withdraw` | `withdraw` | B | 6 | | |
| `checkin.open_asks` | `open_asks` | B | 6 | | |
| `checkin.write_mode_row` | `judge_row_change`, `write_row` | B | 6 | security control off | |
| `replica.export` | `copies::take_out`, no secrets | O | 9 | | |
| `replica.export_with_secrets` | `copies::take_out`, the owner's secrets | O | 9 | secrets out in bulk | secret leaving |
| `replica.import` | `copies::bring_in`, `BroughtIn::batch` | O | 9 | | |
| `replica.seal_image` | `copies::seal_image` | O | 4, 9 | | |
| `replica.hand_over_home` | `copies::hand_over` | O | 4 | | data with no copy |
| `replica.no_other_machine_left` | `NoOtherMachineLeft` draft; `join_on_owners_word` after signing | B | 9 | | |
| `vault.delete` | `end::ask(Delete)` | B | 1 | vault delete | data with no copy |
| `vault.erase` | `end::ask(Erase)` | B | 1 | erase | data with no copy |
| `vault.hand_root_on` | `RootHandedOn` draft | B | 1 | ownership transfer; keys or recovery change | owner locked out |
| `vault.read` | `VaultPart` | B | 1 | | |

## The trial points asked for

1. **Lower moves that could NOT be wrapped as "view and values in, batch and act drafts out"**, with what each wants:
   - `secret::custody::{put, rotate, erase}`: `&mut Keystore` (keys saved or retired before a row names them; verbs-b-18).
   - `secret::broker::admit_use`, `custody::lend`, `custody::reveal`: wrap, but their tickets (`AdmittedUse`, `PendingLend`,
     `PendingReveal`) cannot leave through `CoreAnswer` and are needed after the commit; `PendingLend` cannot be made again
     (random lend id). The Gate must run the `*_outside_body` twin (verbs-b-19).
   - `replica::copies::{take_out, bring_in, seal_image, hand_over}`: a `WholeView` (every row, unnarrowed), plus
     `&Keystore` + `&KeyHandle` (manifest, hand-over seal) and a `FileKey` (image) (verbs-b-25).
   - `people::invitation::InviteDraft::batch` in a rooted vault: the inviter's admission SIGNED but not appended (verbs-b-7);
     `invitation::accept` in a rooted vault gives an act signed by someone else, which an `ActDraft` cannot carry (verbs-b-8);
     `replica::copies::join_on_owners_word`: the signed act of the same commit (verbs-b-26).
   - Values `CoreFacts`/`ActContext` do not hand: the place of the whole vault (verbs-b-2), the `ParentChain` (verbs-b-3), the
     caller's `Proved` and the live `AnswererNow` (verbs-b-22), the Grants the act runs under (verbs-b-16), a binding named by a
     Grant (verbs-b-15), randomness for a nonce or a challenge (verbs-b-1), the pairing pin's checkpoint (verbs-b-12), two
     Settings no notion declares (verbs-b-4, -5), the pack's write-off bound (verbs-b-20).
2. **Several signed acts that depend on each other in one act**: yes, if the Gate signs `CoreAnswer.acts` in order, each with the
   one before as a parent (the frame demands the signer's next number with its last act among the ancestors; `append_many`
   frames such a run), and folds each before the next in the one commit (verbs-b-9, -13). Built: the redeem (`machine.paired`,
   then Grant's give to that machine, then the owner's answer); the removal of a machine (removal, then take-backs); the put-out
   of a person (owner keys' removals, the put-out, the take-backs). It breaks where the acts need DIFFERENT signers: `ActDraft`
   names no signer (verbs-b-10): the way back in is signed by the recovery root, the hand-on by the root, an owner key's removal
   only by an owner key (PE-11) while the remover may be an Admin.
3. **The nine guarded effects can each be named** (they are Check-in's `Name`s); part B names seven: vault delete, erase,
   ownership transfer, keys or recovery change, security control off, secrets out in bulk, world widening. Signing and the
   protected ref arrive with a pack (a test checks no core verb names them). Memory's erase is part A's. The catch: a guard is
   bound to what a verb DECLARES, and a declaration is per verb, not per input; a verb that reaches an effect only for some inputs
   over-asks or under-asks. Built by splitting (verbs-b-28): `grant.make_owner` apart from `grant.give_role`, and
   `replica.export_with_secrets` apart from `replica.export`; the others refuse that input.
4. **Items of "What a bare node can do" with no lower move for a verb**: Check-in has no person's let-go and no person's
   withdraw (both are the core's, verbs-b-21); Machine has payloads but no move for confirming or dropping a held answer
   (`machine.answer_confirmed`, `machine.answer_dropped`; not built here); Secret has no paid lend (a lend declares no money, so
   a paid value is refused) and no person's end of a lend; no notion gives "Bring the Owner back in after a lost device" beyond
   People's way back (built); item 1's "be made by its first act" and item 4's "keep the copies in step" are the Gate's `open`
   and `receive`, not verbs; item 7's money reserve is the Gate's hold at `call`, and with no root no line opens (line-8).

## Not built as designed

Each id is marked in the code on one line.

- **verbs-b-1** (`part_b.rs`) rule 3: no randomness in a body. An invitation's nonce and a pairing link's challenge are the act's id:
  unique per act (GA-3) but made by the host and not secret. A challenge should be handed in by the Gate.
- **verbs-b-2** (`part_b.rs`) no place for the whole vault in `CoreFacts` (grant-2, vault-7, machine-12): Vault's `log_place()` is used.
- **verbs-b-3** (`part_b.rs`) no `ParentChain` in `CoreFacts`: the chain is the place alone; a Grant at a parent project does not
  reach a sub-project in a body's own judgement (Grant on one machine).
- **verbs-b-4** (`people.rs`) the recovery wait is "an owner Setting" no notion declares: read `people.recovery_wait_ms` if handed, else 24 h.
- **verbs-b-5** (`people.rs`) how long an invitation waits is "a Setting" no notion declares: the caller names it.
- **verbs-b-6** (`people.rs`) the invitee who accepts or declines is not in, so People's `prove` cannot prove the caller and no Grant can
  hold the power; the Gate must prove the invitee by the invitation.
- **verbs-b-7** (`people.rs`) a rooted invite needs the inviter's admission signed, NOT appended, inside the row (people-7);
  `CoreAnswer` has "sign and append" only. Built `invite_draft` for the Gate's two steps; the body refuses `gate.body_needs_signed_act`.
- **verbs-b-8** (`people.rs`) a rooted accept appends an act the inviter signed; an `ActDraft` would be re-signed by the acting key.
  The body refuses `gate.answer_cannot_carry_signed_act`; the Gate calls `invitation::accept` itself.
- **verbs-b-9**, **verbs-b-13** (`people.rs`, `machine.rs`) dependent drafts in one act: see trial point 2.
- **verbs-b-10** (`people.rs`, `vault.rs`) `ActDraft` has no signer; several kinds are signed by a key that is not the actor's.
- **verbs-b-11** (`grant.rs`) one power per verb, judged before the body: "taking back is free for the one who gave or holds" and
  "a person's own data: that person" cannot be declared; a giver without `grant.take_back` is refused before Grant's rule.
- **verbs-b-12** (`machine.rs`) the pairing pin: no checkpoint, the root key in force, built from Vault's part.
- **verbs-b-14** (`secret.rs`) a put's value is inside the input bytes: a held put would freeze the value in `gate.held`.
- **verbs-b-15** (`secret.rs`) no Grant carries a binding: the caller names it, Secret checks it is the value's.
- **verbs-b-16** (`secret.rs`) a lend's basis (a further Grant, an Owner's yes) is named by the caller; the Gate must check it
  against `ActHeader::under`.
- **verbs-b-17** (`secret.rs`) a quote names one unit per verb; a paid credential's unit is its line's (`line.unit_of_payer` stands in).
- **verbs-b-18** (`secret.rs`) put, rotate, erase change the keystore: `*_with_keystore`, the body refuses.
- **verbs-b-19** (`secret.rs`) Secret's tickets cannot leave a body. What the Gate must do with `ProofOfCommit` (SE-7): run
  `lend_outside_body` and keep `PendingLend`; commit the batch (custody record, lend row) with the receipt through
  `WriteHandle::apply_proved`; call `core_secret::custody::hand_over(&keystore, &record, pending, &proof)` with the record the move
  gave; hand the `LentValue` to the sandbox port only, then drop it. A refused commit drops the ticket: no byte leaves. A reveal
  the same with `reveal_outside_body` and `hand_reveal`; a use with `use_outside_body`, then `broker::place`, the send,
  `strip_answer`. Tested: the proof holds the lend row's digest the body reported, and the bytes come out only with it.
- **verbs-b-20** (`line.rs`) `write_off`'s bound is "the pack's"; the hold row does not say whose verb it was for: the Owner names it.
- **verbs-b-21** (`checkin.rs`) let go and withdraw are the core's moves in step 3, not a person's: built as verbs over `on_due`
  (only after the cutoff) and `withdraw` (the core's reasons), for a host and for Run.
- **verbs-b-22** (`checkin.rs`) an answer's proof (People's `Proved`) and the answerer's live values are not handed: strength is the
  weakest (a holder's key is refused), "holds the power" is true only for an Owner, the live holders are the Owners.
- **verbs-b-23** (`checkin.rs`) a mode row's changer: an Owner is the only policy holder; nobody is anyone's parent.
- **verbs-b-24** (`replica.rs`) the owner's word lets a restored copy start sends and paid work, but has no amount to quote, so no loss.
- **verbs-b-25** (`replica.rs`) export, import, image, hand-over need a `WholeView` and keys: `*_outside_body`. Bringing an archive
  in IS one batch (`BroughtIn::batch`, the seven steps in Replica's order); only the owner's secrets (Secret's `put`, keystore) and
  the attached files (the Store's large bytes) stay outside it, given back beside the answer for the same commit.
- **verbs-b-26** (`replica.rs`) the "joined" row needs the signed owner's word: `joined_after_signing` after the Gate signs.
- **verbs-b-27** (`vault.rs`) the veto window and the Owners' objections are carried twice, by Check-in (class window, `object`) and
  by Vault's end row (`wait_ends`, `object`, END_LIFE's Held). Built: Check-in carries them; the end row's wait ends at the act's
  moment; the Gate writes the due row and lands it at `tick`. One carrier must go.
- **verbs-b-28** (`grant.rs`) an effect reached only for some inputs cannot be declared per input: split verbs (trial point 3).
- Not marked, found on the way: (a) Pack's own `declaration_part` names the class `checkin.reversible_work`; Check-in declares
  `checkin.class.reversible_work` (pack-1 holds classes as names, so the lookup will fail). (b) An invitation carries no role, so
  the accept gives the person no Grant: PE-4's "the person's record, their Grants and the closed invitation in one transaction"
  has no Grant to write; a role is a second act. (c) A removal by a holder of `people.remove` who is neither an Owner nor the
  giver may have its take-backs refused by Grant's rule, and then the whole removal fails (not tested). (d) Line refuses every
  hold with no root (line-8), so a vault of start C cannot reserve money.

## Open questions and choices marked

None of S1-Q1 to S3-Q2 or the step-0 points changes this module directly; the choices it rests on are the lower crates' and are
marked there (C16 guards bound to the effect, C53 one machine for an invitation and a link, C15 a paid value only against a hold,
C30 Secret retires the keys in an erase, C45 an import as one act). No OPEN or CHOICE mark is added here.

## Invariants not tested here

Part B has no table of states of its own. The lower invariants its tests show through the verbs: GR-5 (the last Owner), CK-2,
CK-4, CK-10, SE-5, SE-7, MA-4 (only `machine.hold` from pairing, through `redeem`'s drafts, not run here: a redeem needs a
rooted vault with a shown link, which needs the Gate's fold), PE-4 (a withdrawn invitation is not accepted). Not testable here:
everything that needs the Gate to sign and fold the drafts (VA-3, PE-8, GR-3 across branches, MA-1 "in one commit"), the veto
window (Check-in with the Gate's `tick`), and the hand-over of the home (two machines).

## Lifted

Nothing.

## For the lead

- Merge: `core_body/mod.rs` gets `pub mod part_b;` (part A's line beside it). `part_b.rs` declares its eight notion files with
  `#[path]`. Its head carries one `#![allow(dead_code, reason = ...)]` until G2 calls `verbs()`, `words()`, `effect_decls()`.
- G2: join `part_b::verbs()` into the core's declaration and the verb table; `part_b::words()` into the words;
  `part_b::effect_decls()` into its effects; declare the nine guarded effects ONCE as `EffectDecl { guarded: true }` from
  `core_checkin::GuardedEffect::ALL`; put `core_machine::settings::setting_keys()` in the key table (`machine.set_residence` needs
  `machine.residence`); hand `grant.role_scope` among `ActContext::settings` of the core's verbs.
- G5: `apply_proved` for `secret.lend` and `secret.reveal` (trial point 1).
- G6 (`call`): the `O`, `B-r` and `B-t` rows of the table, through the functions named in `part_b.rs`'s head; sign `acts` in
  order, chained; prove the invitee of an accept (verbs-b-6); never hold a `secret.put` (verbs-b-14).
- The fixed types: `ActDraft` wants a `signer` (or the Gate a table of kind to signing key); `CoreAnswer` wants "signed, not
  appended" and "appended as it is"; `CoreFacts` wants the vault's place, the `ParentChain`, the caller's `Proved`, the Grants the
  act runs under, and the core's whole-vault verbs a body form with a `WholeView` and the keystore.
- Secret: a public way to make `PendingLend` from the committed `LendRecord`, or keep the Gate running `lend_outside_body`.
- Outside crates added: none.

## Size

- `core_body/`: 2,698 lines in all (`part_b.rs` 452, `people.rs` 438, `secret.rs` 417, `grant.rs` 300, `checkin.rs` 298,
  `machine.rs` 263, `replica.rs` 234, `line.rs` 148, `vault.rs` 144, `mod.rs` 4), of which 843 lines are tests (the
  `#[cfg(test)]` modules) and 1,855 code with comments. 38 tests of part B.
- Last `nice -n 10 cargo check -p core-gate` after touching `part_b.rs`: 0.7 s (first check of the copy: 18 s). Last
  `nice -n 10 cargo test -p core-gate` after a touch: 1.1 s, 40 tests in 0.02 s.

# core-gate, join J1: the act path (`call`, `effect`, `core_body`) joined

Wave w5, Sun 29 Nov 2026. Builder: Claude Opus 5.5. Copy: `build/w5/j1-call/core`. Files changed: `src/call.rs`,
`src/call/hands.rs` (written again), `src/call/tests.rs`, new `src/call/tests_joins.rs`, `src/effect.rs` (one function),
`src/core_body/*.rs` (visibility only). Nothing else in the copy was changed.

## Built: what joined cleanly

- **The Gate's hands are reachable.** The notion modules of part A and part B are `pub mod` (`core_body::part_a::{memory,
  pack, project, schedule, scope, setting}`, `core_body::part_b::{checkin, grant, line, machine, people, replica, secret,
  vault}`). Every input and output form, every verb name and effect name in them is `pub` (they were `pub(crate)`). The
  compiler asked for nothing more: no field named a private type. A doctest on `Gate::call` is a host OUTSIDE the crate:
  it opens a vault of start A, names `core_gate::core_body::part_b::people::{InviteArgs, Invited, INVITE}`, calls, and
  decodes the answer (passes).
- **The 15 routes call part B's functions**, which closes G6-call's TRIAL[gate-g6-16] and its word `gate.hands_not_reachable` (G6-open used the same id for start B's projects, `open/rooting.rs`: two builders took one id; that one stands) (`call/hands.rs`, `run` in place of the body, `after_commit` after it). Table
  below. A lend and a reveal keep Secret's ticket across the commit and spend it with `custody::hand_over_to` /
  `hand_reveal_to` against `Writer::last_proof()` of the act's own commit (SE-7, SE-1; tested: the proof holds the lend row's
  digest and is the last commit); the bytes go to the host's sandbox or recipient port, never to the caller. A put or a rotate is never held (`gate.value_never_held`, verbs-b-14).
- **Outside effects through `call`.** After the body, `write` calls `effect::journal_with` with `JournalFacts {
  idempotent_outside: the verb's, carried: the audience's route with the rows the view served }` (no route is ever stored,
  gate-g6-2, so `carried` is `None` today). The intents and their `gate.intent_open` markers land in the act's one commit;
  the receipt ends `IntentWritten` and the host gets `CallAnswer::Done` with that receipt (the fixed `CallAnswer` has no
  variant for it). `effect::work` then sends: tested with the pack `mail` installed in a start-A vault, its body calling
  `call_port`, a scripted port in `Ports::outside`: one send under the act's id, the outcome recorded, a repeat of the call
  gets the far side's answer kept; an unknown outcome of a verb that is not idempotent is sent once over three `work`s and
  the Owner is asked once. A held act: `call` no longer binds the answer; it hands `journal_with` the header with
  `Origin::HeldResume(held)` and `journal_with` binds it (tested: the ask `Bound` in the act's commit, `Spent` with the
  outcome, a second resume `gate.held_act_gone`). The same path carries the core's `secret.use` (tested: the value is
  placed in the request's header at the one send, and no row holds it).
- **`Origin::Job` in `run`.** The verb is the job's name (`req.verb` is set to it); the row must be the named pack's verb
  and the job the pack's (`gate.job_not_the_packs`), else `gate.job_not_a_verb` (TRIAL gate-j1-1); `req.presented` is not
  read (tested with a bad signature: proved as the pack); the actor is the pack under its own Grant (refused with Grant's
  word without one); the body called is `CompiledBody::call(job name, ..)`. A core job would act as this machine; no core
  job is a verb, so `run` refuses each with `gate.job_not_a_verb` (tick runs them by their moves). `resume_held`, `run` with
  `Origin::HeldResume` and `drop_held` answer `gate.held_act_gone` for a held act that is gone or admitted, writing nothing
  (GA-4, tested).
- **The second person** lives in a vault of start A through `Gate::call` (tested end to end, below).
- **The commit door's finding is kept and named**: `fold_ahead` stays; the test
  `the_commit_door_lands_a_signed_act_the_fold_refuses_as_applied_so_call_folds_the_drafts_ahead` shows the Owner's give
  to himself refused by `call` with Grant's word and one receipt, and the same signed act handed straight to the door
  landed with a receipt "applied" beside a verdict "counts for nothing".
- **Words and purposes**: `call::words()`, `call::purposes()` (empty: `call` makes ids only under purposes declared
  elsewhere) and `effect::words()` (beside the existing `effect::purposes()`), all `pub(crate)`. Test
  `the_words_and_purposes_of_call_and_effect_join_the_cores_declaration`: today `tables.rs` joins neither; joined, the
  core's declaration validates and puts together alone, and no purpose is declared twice.
- **Tests**: 18 new (`call/tests_joins.rs`, all in vaults opened with `Gate::open`, start A in memory, one start C), 2 of
  them ignored with their reasons, plus the doctest. In `call/tests.rs` the job tests fire `Origin::Job` with the job's name
  (the test pack `notes` declares jobs `notes.write`, `notes.list`), and the keystore test now puts a value through `call`.
  The crate: 219 pass, 4 ignored (2 are mine), 11 fail: the same 11 as before this join (3 `tick`, 8 `receive`), none
  mine. `call`: 33 pass, 2 ignored. No warning.

## The 15 hands

| Verb | What the Gate hands it | Works |
|---|---|---|
| `people.invite` (rooted) | `invite_draft`; the admission signed with the acting key, not appended; `InviteDraft::batch(Some(signed))` | yes, until the inviter signs again (gate-j1-4) |
| `people.accept` (rooted) | `invitation::accept` on the narrowed view; the inviter's admission appended as it is and folded ahead | yes, called by an Owner; the invitee cannot call it (gate-j1-15) |
| `secret.put` | `&mut gate.keystore`; saved before the commit | yes (tested) |
| `secret.rotate` | the same | yes (tested) |
| `secret.erase` | the same; keys retired before the commit | yes (tested); keys go even if the commit is refused (gate-j1-5) |
| `secret.use` | `use_outside_body` (admitted now, ticket dropped); an intent with a `RequestFrame` naming the secret; the broker admits and places at the send | yes (tested), through a port named for the effect (gate-j1-6) |
| `secret.use_paid` | the same, under the act's hold from `hold_money` | built, not tested (needs a line and a quote) |
| `secret.lend` | `lend_outside_body`; ticket kept; `hand_over_to` against `last_proof()`; the bytes to the host's sandbox port | yes (tested); refused with `secret.no_sandbox` where the host fills none |
| `secret.reveal` | `reveal_outside_body`; `hand_reveal_to` against `last_proof()`; the bytes to the host's recipient port | yes (tested); refused with `secret.no_recipient` where the host fills none |
| `replica.export` | the raw snapshot as `WholeView`, the tables' kinds, `NoOpenForms`, every custody id as "not opened", fullness, the signing key | yes (tested: the archive verifies, signer is this machine's key, not kept) (gate-j1-7) |
| `replica.export_with_secrets` | nothing: refused `gate.hands_not_built` | no (gate-j1-8) |
| `replica.import` | the raw snapshot, the tables' kinds, the owner's proved key, `BringIn` | reaches Replica (tested: `replica.not_an_empty_place` for the vault's own archive); secrets and files refused (gate-j1-9) |
| `replica.seal_image` | the raw snapshot, the kinds, Secret's file key of this copy's storage id | yes (tested: the image to the host) (gate-j1-10) |
| `replica.hand_over_home` | nothing: refused `gate.hands_not_built` | no (gate-j1-11) |
| `replica.no_other_machine_left` (rooted) | the body's draft signed, then `joined_after_signing` with every Owner's owner keys, in the same commit | reaches Replica (tested: `replica.not_restored_unjoined` on a copy that was never restored) |

## Not built as designed (the trial points)

- **TRIAL[gate-j1-1] A job is no verb, so its firing is judged as the verb of its name** (`call.rs`, `job_not_a_verb`).
  Join fault, two readings: `tick` hands `req.verb = job.name` and says "a job that is a pack's verb"; G6-call's tests fired
  `Origin::Job { job: "notes.sweep" }` with `req.verb = notes.write`, reading the origin as an actor marker only. A
  `core_schedule::JobDecl` names no power, class, effect or input form, so nothing else can be judged (step 2, 4.4 `tick`:
  "runs each as an act that is judged again"; Muse C.3 step 6: "call for the job verb"). The design supports `tick`'s
  reading; built so. The contract should say it: a job either names its verb, or is one.
- **TRIAL[gate-j1-2] Who binds a held act's answer for an effect that leaves** (`write`). Join fault: G6-call bound it in
  `call` (`core_checkin::bind`) and handed `journal` the act's first origin; G7-effect binds only under
  `Origin::HeldResume`. As merged both ran their own half: the ask was bound by `call`, the intent's `answer_bound` was
  `None`, so the outcome would never spend it (the ask stays bound for ever). C29 and step 3 1.17 ("go: bind and journal",
  one move) give the bind to the journal step: `call` now hands `HeldResume` and binds nothing. Cost: a resumed nested act's
  intent names no outer act (the origin carries no `outer`).
- **gate-j1-3, CLOSED in the mail wave.** `Ports` has a sandbox and a recipient of a reveal (`host.rs`); a lent or a
  revealed value goes to that port and nowhere else, and the act's output holds no byte of it (tested).
- **TRIAL[gate-j1-4] A signed-not-appended admission takes the inviter's next number** (`hands.rs`, `Step::Invite`).
  people-7 signs the admission at the invite and appends it at the accept; Vault's frame (`log.rs`, `frame`: "the signer's
  next number") refuses it with `vault.sequence_reused` if the inviter signed anything in between. Tested:
  `an_admission_signed_at_the_invite_is_refused_at_the_accept_once_the_inviter_signed_again`. A fault of the design
  (People's "the admission is a signed act of the inviter, made when the invitation is made and carried in the row" against
  Vault's per-signer sequence, vault-8): the admission must be signed at the accept, or carry no sequence.
- **TRIAL[gate-j1-5] The keystore changes before the commit.** A put whose commit is refused leaves an unused wrapping key;
  an erase whose commit is refused (stale) has retired the keys of a value its row still says is kept. Secret's moves
  (secret-4) give no "retire after the commit".
- **TRIAL[gate-j1-6] `secret.use` names no port.** `UseArgs` holds host, method, path; the effect path needs a declared
  port. Built: the outside port filled under the effect's name `secret.outside_use`. Join fault between part B (the ticket
  consumed "after the commit": `broker::place`, the send) and G7-effect (admit and place at the send, from the intent's
  frame): the send is at a later tick and the ticket cannot be stored, so G7's reading wins (SE-3, judged at each use); the
  body's admission only refuses early. The broker also takes the verb's name as the binding's purpose (gate-g7-12), so a
  value used by `secret.use` must be bound under the purpose `secret.use`.
- **TRIAL[gate-j1-7]** No notion says whether a copy is full for an export: proved full when this machine is the home or
  no machine has a profile.
- **TRIAL[gate-j1-8]** `replica.export_with_secrets`: Secret has no door that opens the owner's values for an archive
  (only `reveal`, whose bytes come after its own commit). Not built.
- **TRIAL[gate-j1-9]** `replica.import`: an archive's secrets need Secret's put with bindings `CarriedSecret` does not
  keep; its files need `Op::UseBlob`, which a batch cannot say (store-10). Refused when the archive has either.
- **TRIAL[gate-j1-10]** No notion says which file key seals an image: Secret's file key of this copy's storage id.
- **TRIAL[gate-j1-11]** `replica.hand_over_home`: its declared input form `replica.hand_over_args` has no type in part B,
  and the new home's `SignedFullCopyMark` and the file key the new home opens the image with have no named source.
- **TRIAL[gate-j1-12] A host could prove nobody in a vault of start A** (`call.rs`, `Gate::present_signing_key`). `open`
  makes the owner's key inside the keystore the host hands over and gives back neither a handle nor a signing. Built: the
  Gate signs its own challenge with the key it signs with, for the host that holds it (the doctest uses it). A second
  person's key is the host's own (its own `Keystore`), as the tests do.
- **TRIAL[gate-j1-13] A host must know each form's type** (`Gate::call`'s doc). `VerbDecl::input` and `output` are names
  (`people.invite_args`) with no schema; nothing maps a name to `people::InviteArgs`. Also needed, and found only by
  failing: which fields of the frame `ActInput` the verb reads (`memory.put_record` refuses a frame with no place,
  `pack.input_frame`), the call's id rule (fresh per act, the same for a repeat), how to present (a signature over
  `challenge_for` under `PURPOSE_CALLER_PROOF`), and that `Done` with a receipt ending `IntentWritten` is not done yet.
- **TRIAL[gate-j1-14]** The commit door lands a signed act the fold refuses, receipted "applied" (G6-call's finding, kept,
  test above). The door should refuse such a plan or return the fold's outcome.
- **TRIAL[gate-j1-15] The invitee cannot accept** (`hands.rs`, `Step::Accept`; ignored test
  `the_invitee_accepts_by_their_own_proof`). Step 3, 1.6, row "accept": "the invited person, on the machine the
  invitation names". People's `prove` (`proof.rs`) proves only a person who is in, `Presented` has no form for an invitee,
  and the invitation names no key and holds no secret (its id comes from the act's id the host made: verbs-b-1). A fault
  of the design and of People: built, the accept is an Owner's act for the person the invitation names.
- **gate-j1-16 (no code built otherwise) In start C a second person can never be proved.** Tested
  (`in_start_c_a_second_person_is_let_in_by_rows_and_can_never_be_proved`): the invite and the accept are rows and the person
  is in; `people.enrol_key` is a signed act and refuses `gate.needs_root`; a key of theirs speaks for nobody
  (`people.key_not_bound`); `Presented::OneMachine` names only the first person (step 2, 4.5 start C: "one machine by
  definition"). Such a person can only be the one an act is for.
- **TRIAL[gate-j1-17] `tick` never routes the Gate's own ask** (ignored test
  `the_owners_send_again_after_an_unknown_send_reaches_the_intent_through_tick`; its twin through `effect::route_settled`
  passes). Join fault between `tick` and `effect`: `tick/markers.rs` `settle_one` hands every settled ask to
  `call::resume_held`; the Owner's "send again" about an unknown send finds no held act (`gate.held_act_gone`), the marker
  is cleared and the intent stays unknown for ever. NOTES-G7-EFFECT's reading (call `route_settled` first) is the one that
  works.

### Can a second person live in a vault through the four entries?

In start A, yes, with three departures from the design's sentence, all through `Gate::call`: the Owner invites
(`people.invite`, the admission signed not appended); the Owner accepts for the invitee (gate-j1-15), the admission is
appended and the person is in by the fold; the Owner enrols the person's first key with the person's proof of possession
(People's voucher "a holder of the power to add people, for a person who holds no key yet", people-6: the person cannot
enrol it, having no key); the Owner gives the role `member` (`grant.give_role`, a signed act: the invitation carries no
role). Then the person, proved by that key, searches (`memory.search`, allowed under the role), writes a record
(`memory.put_record`, applied, not asked), and is refused inviting (`people.invite`) with `grant.missing_power`. In start C,
no (gate-j1-16).

## Open questions and choices marked

Kept from G6-call: `CHOICE[C33]`, `CHOICE[C74]` (also for an archive or an image: not kept), `CHOICE[C37]`, `CHOICE[C28]`,
`CHOICE[C29]` (now carried by the journal step). No OPEN point changes these files.

## Invariants not tested here

- **LN-3, LN-4 through `call`**: a paid act's hold settled or given back with its outcome needs a pack verb that quotes
  money, a line opened on this machine as its issuer and a cap in force; `effect`'s own tests show it with a hand-made Gate.
- **verbs-b-14 through `call`**: `gate.value_never_held` is built; no test makes a put wait (only an agent's or a pack's
  would).
- **GA-9 after a crash between the bind and the outcome**: `effect`'s tests (`ga_9_an_intent_found_after_a_crash_..`).
- `secret.use_paid`, a successful `replica.import` (needs an empty store), a successful `replica.no_other_machine_left`
  (needs a restored copy that has not joined).

## Lifted

Nothing.

## For the owners of the other files

- **`tables.rs`**: in `gate_word_lists()` add the two lines
  `("call (G6, J1)", crate::call::words()),` and `("effect (G7)", crate::effect::words()),`;
  in `gate_purposes()` add `all.extend(crate::call::purposes());` and `all.extend(crate::effect::purposes());`
  (the test above shows the result validates). Declare a port for the core's secret use, or give `UseArgs` a port
  (gate-j1-6).
- **`tick.rs`**: in `markers::settle_one`, call `effect::route_settled(gate, ask, times)` first and go to
  `resume_held`/`drop_held` only on `None` (gate-j1-17; the ignored test then passes). Its three failing tests expect the old
  stubs: `resume_held`/`drop_held` now answer `gate.held_act_gone` for an ask whose held row does not exist, and
  `open::rebuild_tables` is built. A pack's job whose name is no verb of the pack is refused `gate.job_not_a_verb`: `fire`
  may check it when the tables are built.
- **`open.rs`**: give the host its way to sign (or keep `Gate::present_signing_key`, built in `call.rs`; gate-j1-12);
  `OpenArgs` could take the owner's public key made by the host instead.
- **`commit.rs`**: refuse a plan whose signed act the fold refuses, or return the fold's outcome (gate-j1-14).
- **`types.rs`**: `CallAnswer` lacks "intent written" (built as `Done` with that receipt end); `CoreAnswer` lacks "signed, not appended" and "appended as it is" (the hands carry them);
  `ActDraft` lacks a signer (gate-g6-15).
- **Lower crates and the design**: People: a proof for an invitee, or an accept by the inviter's machine (gate-j1-15); the
  admission signed at the accept (gate-j1-4). Secret: retire keys after the commit (gate-j1-5); a door for the owner's
  export (gate-j1-8). Replica: the form of `replica.hand_over_args` and the source of its mark and key (gate-j1-11); which
  key seals an image (gate-j1-10). Pack: a schema or a type id for each named form (gate-j1-13); a job names its verb
  (gate-j1-1).
- Outside crates added: none.

## Size

- Code: `call.rs` 818 lines (was 665), `call/hands.rs` 343 (was 86), `effect.rs` +5. `core_body/*.rs`: visibility only.
- Tests: `call/tests_joins.rs` 721 lines (18 tests, 2 of them ignored), `call/tests.rs` 780 (17), one doctest.
- Last `nice -n 10 cargo check -p core-gate` after a touch of `call.rs`: 6.5 s. Last `nice -n 10 cargo test -p core-gate
  --no-fail-fast` after a touch: 18.2 s; the crate's tests run in 2.6 s, the doctest in 0.3 s.

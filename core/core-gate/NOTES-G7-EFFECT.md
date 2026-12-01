# core-gate, module G7-effect (an effect that leaves the Store): notes of the builder

Job core-trial-build, wave w4, Sun 29 Nov 2026. Builder: Claude Opus 5.5. Files: `src/effect.rs` and `src/effect/{rows,step,
broker,tests}.rs`. Nothing else in the copy was changed.

## Built

- **The seam, unchanged**: `OutsideRequest`, `SendOutcome`, `LookUp`, `OutsidePort`, `journal(view, header, requests, hold,
  times) -> Result<Batch, Refusal>`, `work(gate, times) -> Vec<Receipt>`. Beside it (all `pub(crate)`): `journal_with`
  (the same, with `JournalFacts { idempotent_outside, carried }`, which the header does not carry), `work_report` (the same
  pass, with what waits, what is not here, what the fence stopped, the counts of sends and look-ups), `settle_unknown(gate,
  intent, send_again, times) -> Result<Receipt, Refusal>`, `route_settled(gate, ask, times)` for `tick`,
  `hold_move_for_act(gate, view, call)` for `receive` on a line's issuer, and `pub fn outcomes_of(view, call)` for a host.
- **The intent's row** (`gate.intent`, `IntentRow`), keyed by `IntentKey { call, number }` (the act's stored id, then the
  request's number, so one act is one prefix): the act's id, the verb, the actor and who it is for, the place, the Grants it
  ran under, the outer act, the port, the frozen request bytes and their digest, the id of the act's one hold, whether the
  verb is idempotent outside (frozen once), the bound answer (`AskRef`), what the request carries out (route and rows
  served), the state in `GATE_LIFE`'s words (`IntentState`; only "intent written", "unknown" while an ask is open, and
  "closed" are ever stored), the Run work, the sends begun, the open ask, who said "send again", the broker's receipt of a
  secret's use, the outcome (`Sent { answer }`, `Failed { word, why, before_send }`, `NotConfirmed`), "not here" reported.
- **`journal`** passes `GATE_LIFE.go(Go, BindAndJournal, IntentWritten)`, then gives one batch: per request the intent
  (expected absent) and the marker `gate.intent_open`; for an act resumed from a held act (`Origin::HeldResume`) the go of
  its ask bound to the act in the same batch (Check-in's `bind`). Joined into the act's own commit, the intents and the act's
  rows land together or not at all (GA-1, tested).
- **`work`**, per marker, at most one send of an intent per tick, every move a commit of its own through `commit_at` /
  `commit_call_at`, every change of state through `GATE_LIFE.go` first (`step.rs`):
  1. GA-10: a copy that has not joined sends nothing and looks nothing up.
  2. A port not filled here: left as it is, reported once (a receipt with `gate.not_available_here`).
  3. The first move: the route check and the secret's admission (no bytes); then Run's `enqueue` (work id made from the act's
     id and the number; executor this machine, fence 1), and `idempotent_outside` frozen from the tables if `call` did not.
  4. The work's executor must be this machine (RN-13), else reported and left.
  5. Run's `claim` (this machine's sender worker, this boot), then `start`: "started" journalled in a commit of its own
     BEFORE the send; that commit looks the Grants up again (GA-2: `gate.power_ended` closes the try as revoked and the intent
     as refused before the send).
  6. Run's `fence_check` on the newest copy (RN-13), then `broker::send` with no lock and outside any commit.
  7. Sent or failed: ONE commit (`step::record`): the outcome on the intent, Run's `end` (or `confirm`), the receipt
     `OutcomeRecorded`, the marker cleared; with the act's last open intent also the hold (Line's `settle` on any sent, else
     `give_back`, nothing while one is not confirmed), the bound answer spent (Check-in's `spend`) and the act's kept call
     closed with the outcomes as its answer (GA-3). Tested at one commit number (GA-1).
  8. Unknown (the port said so, or a try of an earlier boot found running or claimed with no end: Run's `after_restart`
     lapse makes it unconfirmed, RN-9; or this boot's try whose lease ran out: `lease_over`): never sent again blindly. First
     `look_up` under the same id: found, recorded; not there, the try closed by that check (`gate.send_not_there`) and back
     to "intent written", sent again (it is not blind); cannot tell: an idempotent verb is sent again under the same id (the
     next tick); any other opens ONE ask (Check-in's `open`, the Owners' rung, a confirm by hand, held on silence, receipt end
     `Held`) and waits; the hold stays held (LN-5, through Line's `on_unknown_outcome`). A second tick opens no second ask.
- **`settle_unknown`**: "send again" (the ask must hold a go): the go spent, an unconfirmed try written off by the Owner who
  answered (RN-4), the intent back to "intent written" with that Owner as the asker of the next try; the next `work` takes
  the work again under the next fence if the executor's lease ran out meanwhile (Run's `take_again`), and sends. "Leave it"
  (a deny, a let go, a withdrawal): closed as not confirmed through `record`; the hold stays held. The `checkin.settled`
  marker of the ask is cleared in that commit.
- **The secret at send time** (`broker.rs`): the request's frame (`RequestFrame { destination, method, path, secret:
  Option<SecretUse { secret, binding }>, payload }`) names a handle; Secret's `admit_use` against the record as it stands, the
  verb's pack's table of requests (`tables::requests_for_broker`) and the act's hold for a paid use; the binding's purpose
  must be the verb's; Secret's `place` puts the value in the header of the `WireRequest` the port gets; the encoded bytes are
  wiped after the send; the answer goes through `PlacedRequest::strip_answer` and `Keystore::mask_known_values` before it is
  written anywhere (tested: no row of the store holds the value; the port got it). A wrong binding is refused before the
  send and the hold is given back.
- **Words** (`effect::words::words()`, 15) and purposes (`effect::purposes()`, 5), for the lead to join.
- **Tests: 20**, all pass (158 in the crate, 1 ignored that is not mine). The port is scripted (answers, failures, unknowns,
  look-ups, an echo of the placed header) and counts the sends per id; no test ends with two sends of an act whose verb is
  not idempotent. Named: `ga_1_the_intents_of_one_act_land_with_the_acts_own_commit_or_not_at_all`,
  `ga_1_the_outcome_its_receipt_and_the_cleared_marker_are_one_commit`, `ga_3_a_repeat_of_the_call_finds_the_far_sides_answer_kept`,
  `ln_3_a_sent_request_settles_its_hold_once`, `ln_4_a_failed_send_gives_the_hold_back`,
  `ga_5_an_unknown_send_that_cannot_be_told_is_not_sent_again_and_the_owner_is_asked_once`,
  `ga_5_an_idempotent_verb_is_sent_again_under_the_same_id`, `ga_5_a_look_up_that_finds_it_records_the_outcome_with_no_second_send`,
  `ga_9_an_intent_found_after_a_crash_is_unknown_and_never_sent_by_itself`,
  `ga_9_after_a_crash_a_look_up_that_does_not_find_it_lets_the_one_send_go`,
  `the_owners_send_again_after_an_unknown_sends_it_once_under_the_same_id` (answered a day later: taken again under fence 2),
  `leave_it_closes_the_intent_as_not_confirmed_and_the_hold_stays_held`, `ga_10_on_a_copy_that_has_not_joined_nothing_is_sent`,
  `rn_13_an_intent_whose_work_another_machine_executes_is_not_sent_here`,
  `a_port_not_filled_here_is_reported_once_and_the_intent_is_left_as_it_is`,
  `a_route_that_may_not_carry_a_row_the_act_was_served_refuses_before_the_send`,
  `a_secret_is_placed_only_at_the_send_and_stripped_from_the_answer_before_it_is_written`,
  `a_secret_named_under_a_binding_that_is_not_the_values_is_refused_before_the_send`,
  `ga_9_the_answer_of_a_held_act_is_bound_before_the_effect_and_spent_after_it`,
  `two_requests_of_one_act_carry_one_hold_settled_once_and_go_under_two_ids`.

## Step 3's rows from "bind and journal" on, and what carries each

| Row of 1.17 | Carried by | Where the built order differs |
|---|---|---|
| go, the effect leaves the Store: bind and journal | `journal` / `journal_with`; `bind_held_answer` (Check-in `bind`) | The Run work is not made here: the seam gives no machine, so `enqueue` is the first move of `work`. The hold was written before by `call` (C37); the intent only names it. |
| intent written: send | `step::written` then `start_and_send`: Run `enqueue`, `claim`, `start`, `fence_check`; `broker::send` | "Nothing in the Store until the outcome is seen" holds for the Gate's rows, not for Run's: three commits (work, claim, "started") come before the send, each with a receipt (gate-g7-15). |
| intent written, found with no outcome and no live try | `step::written`: a try of another boot (Run `after_restart`) or of this boot past its lease (`lease_over`), then `CrashAfterIntent` | Run's lapse writes the try unconfirmed in a commit; the Gate writes nothing of its own, as the row says. A live try of this boot is left alone. |
| sent, or failed: record the outcome | `step::record`, `hold_move`, Check-in `spend`, the kept call | One commit, as the row says. The hold and the bound answer move with the act's LAST intent, not with each (one act, one hold, one answer). |
| unknown, and the effect is a send: look it up | `step::look_up` | In the same tick as the unknown send, with nothing written between. "Not there" closes the try and lets the send go again in the same tick when none was made yet. |
| unknown, and the look-up cannot tell: send again; or ask | `step::look_up`, `open_ask`, `settle_unknown`, `route_settled` | An idempotent verb is sent again at the NEXT tick (one send per intent per tick). The open of the ask has no row of its own (gate-g7-6). The owner's go must also write off an unconfirmed try (RN-4) before the next try. |

## The trial points asked for

1. **What the contract lacks for an effect outside.** (a) How a body says it: `call_port(port, input)` exists but is a call
   that answers at once; no `VerbDecl` field says that a verb's effect leaves the Store or through which port (gate-g7-17;
   G3 guesses it from money, losses and the class: gate-g3-4); the frame of a request (destination, method, path, the
   secret's handle, payload) is the Gate's here and should be core-pack's so a body can build it (gate-g7-4); no Grant
   carries a secret's binding (gate-g7-11) and no verb declares a purpose (gate-g7-12). (b) How it gets the far side's
   answer: it cannot. Built: the stripped answer lands on the intent and as the act's kept answer, so a HOST repeating the
   call gets it (GA-3). A pack's body sees neither (the core's tables are not in its view; a feed entry carries a key, not a
   body): gate-g7-14. The contract needs one of: `VerbDecl.answer_kind`, a kind of the pack's own that the outcome commit
   writes, keyed by act and request number (one commit, keeps GA-1; recommended), or `VerbDecl.on_outcome`, a verb of the pack
   the Gate calls after the outcome as an act of its own (a second commit and receipt). (c) `idempotent_outside` exists, but
   the seam's `journal` gets no declaration, so it is frozen by `journal_with` or at the first move.
2. **"Bound before the effect, spent after it" in rows: yes.** The ask's row is `Bound` (to the held act's id) in the act's
   own commit, stamped with its receipt beside the intent; `Spent` in the outcome commit, stamped with that receipt (tested).
   Two limits: `bound_to` holds the held act's id, not the call's (Check-in's `spend` checks `act == ask.act.held_act`); and
   an act that was never held has no answer to bind, only its intent.
3. **An ask about an unknown send that is never answered**: the intent stays "unknown", the hold held (LN-5), the try closed
   as failed with `gate.send_outcome_unknown` (or unconfirmed after a crash), and the marker stays: `work` reads that one row
   at every tick and writes nothing. No wait runs out on the Owners' rung and no cutoff is declared, so nothing ever ends it
   (gate-g7-19); Line's write-off needs a bound that no declaration carries (gate-g7-18). It needs a Setting for how long such
   an ask waits before it is held with a card, and the write-off bound declared on the verb.
4. **One act with two outside requests has ONE hold** (LN-6), named by both intents and moved once, with the last outcome:
   any request sent settles the whole hold (no cost reported pays it all), all failed give it back, one not confirmed and none
   sent keep it held (tested: settled in the commit of the second outcome). **"The same act's id" for the second**: request 0
   goes under the act's id, request n under an id made from the act's id and n (gate-g7-5), because `OutsidePort` carries one
   id and a far side asked by the act's id alone could not tell the two apart. Step 3 speaks of one effect per act; no RN, LN
   or GA rule names an act with two.
5. **A try of a Run per send is too heavy for a plain send.** Run's table forced: a work row that travels and is rewritten at
   every move (run-8), a try row, a ready row, a journal entry; three commits before the send (enqueue, claim, start) and one
   after, each with its own receipt, so one mail is five receipts. It buys exactly three things: "started" before the send with
   the boot (the crash test of GA-9 and RN-9), the fence (RN-13), the executor's lease. A `claim_and_start` move in Run (one
   transaction, as its own `claim_due` already joins two notions' rows) would make it two commits. It also forced two rules to
   be bent: a kind that may not be taken again gets a next try only from a person (gate-g7-1), and an unconfirmed try blocks
   the idempotent send again until a write-off (gate-g7-2).

## Not built as designed

- **gate-g7-1** (step.rs, the next try). Step 3 1.17: "not there: intent written" and "a verb declared idempotent is sent
  again"; Run's RN-5 and `next_try` give a next try of a kind that may not be taken again only to a person. The send's work is
  of that kind (the page's default for effect-tasks, so that Run never sends again by itself). Built: the Gate asks for the
  next try in the name of the act's starter (or of the Owner who said "send again").
- **gate-g7-2** (step.rs). RN-4: an unconfirmed try blocks the next until a receipt or an Owner's write-off; GA-5 sends an
  idempotent verb again after "cannot tell". Built: the look-up is Run's "check", `confirm` closes the try as failed with
  `gate.send_outcome_unknown`. For any other verb the Owner's "send again" writes it off (as RN-4 says).
- **gate-g7-3** (broker.rs, the route). "The Gate checks the route before every call that leaves." The header carries neither
  the rows the view served nor the route, and no notion keeps the owner's choice of routes per world (Scope's notes). Built:
  `journal_with` takes them from `call` (`Carried`), and the check runs before the try is made and again right before the
  send, on the route frozen at the bind; with `journal` alone there is nothing to check.
- **gate-g7-4** RESOLVED in the mail wave (the frame is `core_pack_api::RequestFrame`; `NOTES.md`, the eighth round). Was: (rows.rs) the request frame is the Gate's; it belongs in core-pack. A request that does not read as the
  frame is sent as an opaque payload with no secret.
- **gate-g7-5** (rows.rs) the id of request n > 0 (above).
- **gate-g7-6** (step.rs). `GATE_LIFE` has no row "unknown, the ask is open" and no Unknown -> Unknown by "send again; or
  ask". Built: the open rides on "look it up: cannot tell" (Unknown -> Unknown); the answer takes Unknown -> IntentWritten
  (send again) or Unknown -> Closed (record the outcome).
- **gate-g7-7** (step.rs) the lease of a send's try and executor: 60 s, fixed; no Setting declares it.
- **gate-g7-8** (step.rs). Check-in's asker is a person who never answers (CK-2); the Gate's own ask has no person, and the
  act's actor may be the Owner who must answer. Built: this machine's id stands as the asker, of kind agent.
- **gate-g7-9** (effect.rs) `journal` is handed no machine, so Check-in's `bind` is made with the ask's own deciding machine
  (CK-11 is then `call`'s: it runs where the held act is).
- **gate-g7-10** (rows.rs) the request bytes sit in the row; a blob cannot be named from a batch (store-10, gate-g5-2).
- **gate-g7-11** (rows.rs) the binding is named by the request (as verbs-b-15).
- **gate-g7-12** (broker.rs) "the purpose its verb declared": the verb's name stands in.
- **gate-g7-13** RESOLVED in the mail wave (`look_up` is handed the wire request with the login placed; `NOTES.md`, the eighth round). Was: (broker.rs) `look_up(act)` carries no request, so no key is placed for it; its answer is masked with the
  keystore's known values only, and a non-text answer of a request that names a secret is not kept.
- **gate-g7-14** (rows.rs) the far side's answer is not readable by the pack (above).
- **gate-g7-15** (step.rs) three commits before one send (above).
- **gate-g7-16** (step.rs) Run's `WorkOutcome` has no "unknown": a try whose send could not be told ends as failed with the
  cause `gate.send_outcome_unknown`, and the work row that travels says "failed" with that cause. Run has no move by which a
  live holder says "the outcome is unknown" (only a lapse makes a try unconfirmed).
- **gate-g7-17** RESOLVED in the mail wave (a port's operations say the reach; `NOTES.md`, the eighth round). Was: (effect.rs) no declaration says an effect leaves the Store or through which port (above).
- **gate-g7-18** (step.rs) "leave it" closes the send, not the money: the hold stays held; Line's write-off is an Owner's act
  after the pack's bound, which no declaration carries.
- **gate-g7-19** (step.rs) an ask nobody answers never ends (above).
- Smaller, unmarked: the request table's class (`Classified`) is kept in the use's receipt and not judged further ("the Gate
  judges the class": against what, no part says); a send's try names the first of the act's Grants as the one it started
  under (`StartedUnder.grant` holds one).

## Open questions and choices marked

`CHOICE[C29]` (bind before, spend after, never restarted by itself), `CHOICE[C37]` (one hold per act, written before the act),
`CHOICE[C43]` (only the issuer writes the hold), `CHOICE[C50]` (one executor; the fence before every effect outside),
`CHOICE[C75]` (the pack declares what may be sent again). No OPEN id is touched by this module.

## Invariants not tested here

- **GA-2 at the send**: a Grant taken back between the call and the claim or the start ends the intent as refused before the
  send (`step::power_ended`, and the start's own branch). Not tested: it needs an ended Grant in `GrantPart`, which only
  Grant's fold makes.
- **RN-13 when the fence falls between the start and the send** (`fence_check` refuses): built, not tested; tested is the
  intent whose work another machine executes.
- **LN-1, LN-7 on a machine that is not the line's issuer**: the hold's move is refused here (reported) and left to the
  issuer; `hold_move_for_act` is for `receive` there. Needs two stores.
- **GA-10 for an intent that came with a restored image** after the copy joins: Run's `from_image`; not tested.
- **GA-4, GA-6** in their own right are `call`'s and the commit door's; here every move expects the rows as read.

## Lifted

Nothing. The fence before every send of today's engine (`src/outbound/dispatch_pipeline/transport.rs:125-182`) is reached
through Run's `may_act`, which lifted its shape.

## For the lead

- **call.rs**: on an outside port `call_port` collects an `OutsideRequest` and answers empty bytes ("journalled"); after the
  body, `journal_with(view, header, requests, hold, &JournalFacts { idempotent_outside: Some(decl.idempotent_outside),
  carried: audience.route + CarriedRow::from_shown over view.shown() }, times)` joined into the act's commit with end
  `IntentWritten` through `commit_call*`. Write the hold first (C37) and hand its id. Do not bind a held act's answer: `journal`
  does it for `Origin::HeldResume`.
- **tick.rs**: for every `checkin.settled` marker call `effect::route_settled(gate, AskId, times)` FIRST; `None` goes to
  `call::resume_held` / `drop_held`; `Some` is done (its marker cleared, or a refusal while the ask still waits). Then
  `effect::work` once per tick (or `work_report`). Never claim or start tries of the Run kind `gate.send`; `lease_over` on them
  is harmless.
- **open.rs**: Run's `after_restart` at open (this module also does it lazily for its own tries).
- **receive.rs**: when an intent with its outcome arrives on the line's issuer, `effect::hold_move_for_act` gives the batch.
- **Words and purposes**: join `effect::words::words()` and `effect::purposes()`.
- **Other crates** (not changed): core-pack: the request frame; `VerbDecl.leaves_through` (ports), a purpose, and
  `answer_kind`; a Grant's secret binding. Run: a `claim_and_start` move; a move by which a live holder marks its try's
  outcome unknown. Check-in: an asker that is the core. Line: a write-off bound on the verb. A Setting for the lease of a send
  and for how long an ask about an unknown send waits.
- No outside crate added.

## Size

Code 1,524 lines (`effect.rs` 341, `effect/rows.rs` 293, `effect/step.rs` 726, `effect/broker.rs` 164); tests 781 lines
(`effect/tests.rs`, 20 tests). Last `nice -n 10 cargo check -p core-gate` 3.2 s and `nice -n 10 cargo test -p core-gate` 5.8 s
after a touch of `effect.rs` (the first check with the lower crates about 25 s); 158 tests in the crate pass.

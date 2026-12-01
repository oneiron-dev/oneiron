# core-gate, module G6-call: `Gate::call`, the life of one act

Wave w4, Sun 29 Nov 2026. Builder: Claude Opus 5.5. Copy: `build/w4/g6-call/core`. Files: `crates/gate/src/call.rs` and
`crates/gate/src/call/{held,hooks,nested,sign,hands,tests}.rs`. Nothing else in the copy was changed.

## Built

- **The seam, kept**: `Gate::call`, `run`, `resume_held`, `drop_held`. Added: `Gate::challenge_for(call, times)` (the
  challenge a caller's key signs), `HeldAct`, `FrozenActor`, `FrozenOrigin`, `held_key`, `read_held`, `call::words`.
- **`run`**, in this order: the verb in the table of verbs; the proof (`judge::prove_actor` against `challenge_for`); the
  repeat (GA-3: `find_call`, the digest of the request with the proved actor; the first answer, the stage "held", or
  `gate.call_id_reused`, all writing nothing); the judgement (`judge_flight`: G3's steps copy, frame, power, Settings,
  readers, audience, then Check-in, then Line); the hooks before the verb; the wait; the hold; the body; the write.
  Every change of the act's state passes `GATE_LIFE.go`.
- **A refusal after the proof** leaves a refusal's receipt in a commit of the receipt alone (plus the hold given back),
  through `commit_call_at` so that it is not kept as the act's answer. A refusal before the proof (no verb, no proof) writes
  nothing: there is no proved actor to name (Muse C.2 steps 1 and 3 say the same). `NotHere` is refused
  `gate.not_available_here` ("passing on is not built").
- **The wait** (`held.rs`): ONE commit of the held row (`gate.held`: call, verb, the frozen input, the call's place, the
  frozen actor and origin, who it is for, the request's digest, the effect's fingerprint, the ask's id, the Grants, what it
  reaches, the seq read) and its ask (Check-in's `open` with the ladder G3 built: the ask row, the due row of the first
  rung's wait, a notice owed), the receipt "held", and the key of the call at the open stage "held". A read never waits
  (GA-8): for a read Check-in is not asked.
- **Money**: `Money::Hold` from the judgement goes to Line's `hold` on the snapshot, with `ThisMachine` and the cap; the
  hold's batch is committed BEFORE the act's commit (`commit_at`, no key of the call); `AskIssuer` is refused with Line's
  `issuer_unreachable` (forwarding is not built); a later refusal gives the hold back (`give_back`, "refused before sent")
  in the refusal's commit.
- **Hooks** (`hooks.rs`): the hooks of `Tables::hooks_on`, in that order, of packs that run here with a body whose pin is in
  force, filtered by the actor's class; outcomes checked with `core_pack::check_outcomes`. Before: continue, rewrite (the act
  is judged again on the new input; the request's digest stays), skip (`gate.skipped_by_hook`), add a note. After (before
  the commit): continue, add a note, annotate. A hook's ask, a redaction, a proposal and an enqueued call refuse with
  `gate.not_built` (left to build, below).
- **The body, with no lock held**: a core verb gets `(run)(&cx, &view, &input, &facts)` with `CoreFacts` filled from the read
  state and `signer` = the key this machine holds that speaks for the actor; a pack's body gets
  `CompiledBody::call(name, &cx, &view, &input, &calls)` through `Judged::view`. The verbs whose step needs the Gate's hands
  are routed first (`hands.rs`, below).
- **`CoreCalls`** (`nested.rs`, `GateCalls`): interior mutability, a `RefCell<&mut Gate>` lent for the length of the body.
  Chosen because `CoreCalls::call_verb` takes `&self` and the body wants the inner act's answer as bytes while it runs; a
  queue could not answer it. `call_verb` enters `run` with `Origin::Nested { outer, chain }`, chain = every holder of the
  outer act plus the calling pack; the inner call's id is made from the outer id and the number of the call inside the
  body. `call_port`: refused on a copy that has not joined (GA-10), refused for a port that is not a declared port filled in
  `Ports::outside`, else it collects an `effect::OutsideRequest` and answers nothing.
- **After the body**: `check_batch`; a read that collected an outside request is refused (`gate.read_wrote`); the audience
  bound over what the view showed (`Audience::bind`); the hooks after; the core verb's drafts signed with the acting key in
  order, the first naming the log's heads, each later one the one before (`sign.rs`), with no key: `gate.no_key_here`.
- **The write**: a NEW read state; `judge_again` (GA-2); the drafts folded ahead with `fold_run` on that state (each must
  count; `check_ways_remain`, VA-3); the rows the judgement read pinned (`Expected::Version` of the rows of the Grants the
  act runs under, and the role table's default row and vault slot); a resumed act's answer spent (`spend`, or `bind` when it
  collected outside requests) and its held row deleted, both expecting the rows as read; the intents through
  `effect::journal` when there are outside requests (then the end "intent written"); `keep_answer` unless the verb says it
  is not kept; `commit_call_at`. On `gate.stale`: `receipt_only` (plus the hold given back) in a second commit (GA-6).
- **After the commit**: with no root, the folded state is made again from the rows when the commit touched a part's rows;
  `open::rebuild_tables` when it touched `pack.catalogue` (a stub here; its `gate.not_built` ignored).
- **`resume_held`**: the held row read; Check-in's `spend` checked on the ask as read (settled with a go, this act, this
  effect); `Held -> Resume -> Go`; the act goes on from the body with the frozen input, judged again without a proof and
  without Check-in, the effect's fingerprint made again from the frozen input and compared; its commit spends the answer and
  deletes the held row, so of two resumes exactly one lands (GA-4, GA-9). Not admitted (gone, not settled): nothing written.
- **`drop_held`**: `Held -> Drop -> Dropped`; the ask closed (withdrawn when it still waits or holds an unbound go; nothing
  when it already ended without a go); the held row deleted; a receipt "dropped" with the word; the key of the call removed,
  so the same request may ask again.
- **Tests: 17, all pass** (155 in the crate, 1 ignored, G4's timing test). Start C bench: `ga_1_an_applied_act_and_its_receipt_land_at_one_commit_number`,
  `ga_1_a_refused_act_has_a_receipt_and_no_row_of_its_own` (also: a person without the power, refused with Grant's word),
  `ga_2_a_grant_taken_back_between_the_judgement_and_the_write_refuses_and_writes_nothing`,
  `ga_3_the_same_request_gives_the_first_answer_another_is_refused_a_refusal_runs_again`,
  `ga_4_a_held_act_is_admitted_once_and_the_second_resume_is_refused`, `ga_6_a_stale_batch_lands_nothing_and_its_refusals_receipt_does`,
  `ga_8_a_read_with_always_ask_in_force_does_not_wait`, `ga_9_an_answer_bound_to_one_act_is_spent_by_no_other`,
  `a_dropped_held_act_leaves_a_receipt_its_row_gone_and_its_ask_closed`, `a_packs_body_cannot_write_another_packs_table`,
  `a_nested_call_leaves_two_receipts_the_inner_naming_the_outer` (and first refused with Grant's word while the pack on the
  way holds no Grant), `a_record_put_by_a_core_verb_is_found_by_the_cores_search_through_the_same_call`,
  `a_hook_before_the_verb_may_skip_it_or_rewrite_its_arguments_which_are_then_judged_again`,
  `the_fifteen_verbs_that_need_the_gates_hands_are_routed`, `a_verb_that_needs_the_keystore_is_refused_with_the_word_that_names_its_step`,
  `the_words_of_this_module_are_declared_under_the_gate`. Start A bench (the rooting commit through `fold_run`):
  `a_core_verbs_draft_is_signed_with_the_acting_key_and_folded_in_the_acts_one_commit` (and `gate.no_key_here` without the key).

## The order: the design's and the built one

| # | Step 2, 4.4 row `call` | Step 3, 1.17 "prove and judge" | Built, in this order | Why it differs |
|---|---|---|---|---|
| 1 | Replica: has this copy joined | has this copy joined | the verb in the table of verbs | the copy check needs the verb's declaration (does its effect leave), and so do the frame and the proof's origin |
| 2 | People: prove the caller | the person is proved | People: prove, against a challenge made for this call | the challenge is the Gate's (gate-g3-22, gate-g6-1) |
| 3 | | | the repeat (GA-3) | in neither list; it must come before any new work, and the request's digest names the PROVED actor, so after the proof |
| 4 | | | Replica: has this copy joined (GA-10) | moved after the repeat: a repeat writes nothing anyway |
| 5 | | | the frame (`read_input`) | the place is in the frame and Grant judges at it (gate-g3-7) |
| 6 | Grant: judge | the power in a live Grant | Project's chain and Setting's role table, then Grant | Grant is handed the role table and the chain, which are Setting's and Project's (gate-g3-8) |
| 7 | Setting: the values in force | the Settings in force | Setting: the pack's keys in force | as designed, but after Grant (6) |
| 8 | Scope: audience and route | audience and route compared | Scope: the readers and the audience bound; the route not | the audience's rows exist only after the body (gate-g3-13); no route is stored anywhere (gate-g6-2) |
| 9 | | | the hooks before the verb | in no list. Before Check-in and Line, so that a held act freezes the rewritten input and a hold is for the rewritten amount; the brief had them after Line |
| 10 | Check-in: does it wait; a settled answer | does it wait, or a settled answer | Check-in, for a write only; a wait is one commit and ends `call` | GA-8; the ladder is built without the payer, who is Line's and comes after (gate-g3-18); "a settled answer" is found only through a held row, at `resume_held` |
| 11 | Line: hold | the hold | Line: the hold, in a commit of its own | as designed (C37) |
| 12 | Secret: lend a key to the broker | the secret lent to the broker | not here | the lend is a step after the commit, against its proof (SE-7); and the functions are unreachable (gate-g6-16) |
| 13 | the body | | the body, no lock held | as designed |
| 14 | | | check the batch; bind the audience; the hooks after; sign the drafts | the step 2 row has the body then the commit; these sit between |
| 15 | Store: one commit | ("the power is looked up again inside it") | judged again on a new read state; the drafts folded ahead; the rows read pinned; one commit | GA-2 cannot be inside the Store's commit (gate-g5-8): it is just before it, under `&mut Gate`, with pins |
| 16 | | | stale: a second commit of the receipt | GA-6 |
| 17 | | | after: the parts made again from rows (no root); the tables built again | gate-g6-9 |

## Not built as designed

- **gate-g6-1** (`call.rs`, `challenge_for`). The fixed `CallReq` carries no challenge and the Gate keeps no state between a
  host's two steps. Built: the challenge is the vault, this machine, the call's id as the nonce and the authority moment. A
  replayed proof is stopped by GA-3 (same id, first answer), not by a fresh nonce; a proof made for one call id is good for
  that id at that moment only.
- **gate-g6-2** (`judge_flight`). No notion stores the route a call that leaves would take (seam 4's world choice of routes):
  the audience is bound with no route, so `Route::check_all` never runs.
- **gate-g6-3** (`judge_flight`). Check-in's `GoBasis` has no "a settled answer". A resumed act's `Judged::wait` carries
  `NeverAsk` with nothing bypassed, which nothing reads; the answer is checked and spent by Check-in's `spend`.
- **gate-g6-4** (`hold_money`). A hold whose issuer is another machine is refused with Line's `issuer_unreachable`: the path
  between machines is not built.
- **gate-g6-5** (`hold_money`). `ReceiptEnd` has no end for "a hold before the act": the hold's commit leaves a receipt
  ending "applied" under the act's call, whose `changed` names the hold's rows. A reader of receipts sees two "applied" for
  a paid act.
- **gate-g6-6** (`run_body`). DESIGN.md 4.3 item 12 passes a verb whose body is not here to a machine that has it; not
  built: `gate.not_available_here`.
- **gate-g6-7** (`write`). Neither `Receipt` nor `CallAnswer` has a field for a note or an annotation: what hooks add is
  collected and dropped. "Annotate the receipt" cannot be built without a field.
- **gate-g6-8** (`refuse`). Step 3's table has no row from "go" to "refused" for a body that refuses or answers a batch that
  fails the checks (`check_batch`, the audience, a draft that counts for nothing). Such refusals are written with no move of
  `GATE_LIFE`. GA-2 at the write is passed as "apply: stale" then "stale: refuse", the closest rows.
- **gate-g6-9** (`after_commit`). With no root the parts are the rows, and the commit door moves the folded state only
  through signed acts. After a commit that touched Grant's, Setting's, Machine's or Memory's entity rows, the Gate makes
  every part again with `Folded::from_rows` (scans of `memory.entity`, Grant's and Setting's tables): the next call sees the
  change (Muse D.6 says the same). Cost: those scans after every such commit.
- **gate-g6-10** (`held.rs`). The held act's "preview" is not built: it needs the body run at hold time, and nothing says
  what the preview of a pack's opaque batch is.
- **gate-g6-11** (`hold_act`). The asker's lineage and forks (CK-2) are Run's and no run is named for a call: only the asker
  itself never answers.
- **gate-g6-12** (`close_ask`). Check-in has no withdraw reason "the held act was dropped": built "pack switched off" when
  its pack no longer runs here, else "the asker's run was cancelled".
- **gate-g6-13** (`nested.rs`). The design sets no bound on calls inside calls; two packs that call each other would recurse
  until the stack ends. Built: at most eight holders on the way (`gate.nested_too_deep`). `Origin::Nested` carries holders,
  not verbs, so a loop cannot be told by the verbs on the way. CHANGED by need G1: the holders on the way never grew
  past the packs that take part, so a loop was not stopped; built now: at most eight calls inside calls running at one
  moment, counted by the open Gate where they start (`run_nested`).
- **gate-g6-14** (`call_port`). A port another pack offers (DESIGN.md 4.3 item 11, "a port they declared") has no runner
  here; only the ports through which an effect leaves (`Ports::outside`) are built. RESOLVED by need G1: the one pack a call
  names fills an operation inside, through the verb of that pack that says it fills it.
- **gate-g6-15** (`sign.rs`). `ActDraft` names no signer (verbs-b-10) and the Gate keeps one signing key. The key signs only
  when it speaks for the actor (the person's bound key, or the machine's own key): a nested call's drafts, a pack's, and
  anyone's whose key is not this machine's end in `gate.no_key_here`.
- **gate-g6-16** (`hands.rs`). The 15 functions the Gate must call for the verbs "a body cannot be" are in PRIVATE modules of
  `core_body::part_b` (`mod secret;`, `mod replica;`, `mod people;`, not `pub(crate) mod`). No path from `call.rs` reaches
  them. Each such verb is routed by name and refused `gate.hands_not_reachable`, whose reason names the function, what the
  Gate hands it and what it does after the commit. The route stops the plain `CoreVerbFn` of `secret.lend` from landing a
  lend's rows and dropping its ticket.
- **Marked again where it bites**: gate-g3-13 (the audience bound after the body), gate-g4-4 (`FoldStep` has no word: the
  rule's word is read from the verdict row of the step's batch), gate-g3-4 (a port call is known only while the body runs).

### The 15 verbs that need the Gate's hands

| Verb | What the Gate must hand | The function (`part_b`) | After the commit | Here |
|---|---|---|---|---|
| `people.invite` (rooted) | the admission signed, not appended | `people::invite_draft` | `InviteDraft::batch` in the same commit | refused; with no root its body runs as rows |
| `people.accept` (rooted) | the act the inviter signed, appended as it is; the invitee proved by the invitation | `core_people::invitation::accept` | | refused; with no root its body runs |
| `secret.put` | `&mut Keystore` | `secret::put_with_keystore` | commit once `is_saved()`; never held (verbs-b-14) | refused (tested) |
| `secret.rotate` | `&mut Keystore` | `secret::rotate_with_keystore` | the same | refused |
| `secret.erase` | `&mut Keystore` | `secret::erase_with_keystore` | every key retired first | refused |
| `secret.use` | the ticket `AdmittedUse` | `secret::use_outside_body` | `broker::place`, the send as an intent, `strip_answer` | refused |
| `secret.use_paid` | the ticket, under this act's hold | the same, paid | the same | refused |
| `secret.lend` | the ticket `PendingLend` | `secret::lend_outside_body` | `custody::hand_over` against `Writer::last_proof()` (SE-7) | refused |
| `secret.reveal` | the ticket `PendingReveal` | `secret::reveal_outside_body` | `hand_reveal` against the proof | refused |
| `replica.export` | a whole view, the keystore and a key | `replica::export_outside_body` | the image to the host | refused |
| `replica.export_with_secrets` | the same, with the owner's secrets | the same | the same | refused |
| `replica.import` | a whole view | `replica::import_outside_body` | the owner's secrets by Secret's put, files staged as blobs, same commit | refused |
| `replica.seal_image` | a whole view, a file key | `replica::seal_image_outside_body` | the sealed image to the host | refused |
| `replica.hand_over_home` | a whole view, this machine's key | `replica::hand_over_outside_body` | | refused |
| `replica.no_other_machine_left` (rooted) | the owner's word the Gate signed | `replica::joined_after_signing` | the "joined" row in the same commit | refused |

## The trial points asked for, plainly

1. **Where the design's order of `call` cannot be followed**: the table above. The verb comes first; the repeat is in no list
   and needs the proof; Grant needs Setting and Project first; hooks are in no list; the audience's rows exist only after the
   body; Check-in's ladder wants Line's payer, which comes after it; Secret's lend is after the commit; the second judgement
   is after the body and before the commit, not inside it. G3's composite `judge_call` is not used by `call`: it proves inside
   itself, so the repeat cannot sit between the proof and the judgement, hooks cannot sit before Check-in, and a resumed act
   (no proof, no Check-in) cannot use it. `call.rs` composes G3's steps itself (`judge_flight`); the proof is made once.
2. **What "no lock is held while a body runs" costs**: the act is judged twice. The first judgement is all of G3's steps
   (the chain, the role table, Grant's `judge_all`, the Settings, one scope value per holder with its scans of rooms, threads
   and projects, the audience, Check-in, Line). The second (`judge_again`, on a new read state) is the copy, the actor's
   standing and key, the machines, the chain and the role table again, Grant's `judge_all` again, GR-8. Pinned as
   expectations of the write: the rows of the Grants the act runs under, the role table's default row and vault slot, the
   body's own expectations, the ask row of a resumed act, the held row. Not pinned: the other Settings in force (a Setting
   changed between the call and the write is not caught; Muse's "Settings digest" is not built). A core verb's signed acts are
   folded twice (ahead, and again by the commit door), each paying Vault's signature checks twice (G4's cost). A read pays
   the second judgement too, and a commit of its own: its receipt and its key of the call, which keeps the read's whole
   answer for a repeat (a search's hits) unless the verb says it is not kept.
3. **Can a nested call commit by itself while the outer act has not?** Yes, as built and as step 2 says. If the outer act
   then goes stale or is refused, the inner act stays committed: its receipt names an outer act whose receipt says
   "refused". Nothing rolls back. What keeps a retry safe: the inner call's id is made from the outer's id and the call's
   number in the body, so when the caller calls the outer act again the inner call is a repeat (GA-3: the first answer, no
   second effect). A retry whose body calls in another order gets `gate.call_id_reused` for the shifted call. The outer
   body's view does not see the inner commit, and the inner commit moves the store, so an outer batch that expects a row the
   inner act wrote goes stale every first time; its retry succeeds. An inner act that waits for an ask gives the body
   `gate.nested_act_held`.
4. **What a held act must freeze** so that "the exact effect asked about" is checkable: the call id, the verb, the input
   bytes the body will run with (after hooks), the call's place (the frame's place is read again from it), the actor as
   proved, who it is for, its origin, and the effect's fingerprint `effect_of(call, verb, input, place)`, which the ask
   holds; plus the request's digest for GA-3. At resume the fingerprint is made again from the frozen row and compared, and
   Check-in's `spend` checks the act and the effect against the ask. The fingerprint does not cover the actor or who it is for
   (the ask's act id, the held id, ties them to the call). Settings are not frozen: the body runs with those in force at
   resume, so what runs may differ from what was asked about in everything but the input.
5. **The 15 handle-needing verbs**: the table above. The Gate's part of each is known; none could be called (gate-g6-16).
6. **What `CallReq`, `CoreFacts`, `ActContext`, `CommitPlan` lack** (not edited; wrapped where possible):
   - `CallReq`: no challenge (gate-g6-1).
   - `CoreFacts`: no scope value of the caller (verbs-a-1), no `ParentChain` (verbs-b-3), no Grants the act runs under
     (verbs-b-16), no place of the whole vault (verbs-b-2), no `Kin` (verbs-a-17), no table of bodies (verbs-a-18). The Gate
     HOLDS each of these in `Judged` when it calls the body (`power.chain`, `readers`, `under()`), and cannot pass them.
   - `ActContext`: no proof of the caller (`Proved`: strength, owner grade; verbs-b-22), no Grants under.
   - `CommitPlan`: no split of the Gate's rows (pins, spend, held row, given-back hold) from the body's (gate-g5-11), no
     request digest (handled by `commit_call_at`), no moment, no notes.
   - Beside them: `CallAnswer` has no "intent written" (the answer is `Done` with `receipt.end == IntentWritten`);
     `Receipt` has no notes (gate-g6-7); `ReceiptEnd` no "hold placed" (gate-g6-5); `GoBasis` no "settled answer"
     (gate-g6-3); `FoldStep` no word (gate-g4-4).
7. **Found on the way**:
   - The commit door lands a signed act whose fold REFUSES it as "applied" (it records only the act's verdict): the start-A
     test's first try gave the Owner a Grant (`grant.own_widening`) and, without the fold ahead, the act would have been
     receipted "applied" while the log said "counts for nothing". `call` folds the drafts ahead and refuses with the rule's
     word.
   - In start C only the first person can be proved (`Presented::OneMachine`); `part_from_rows` binds no key, so no second
     person can ever act on a vault with no root. "A person without the power" is tested as the person an act is for.
   - In start C Line holds nothing (line-8), so the money path is built and not run by a test.
   - `checkin.answer` is a write of class `reversible_work`: an Owner answers without being asked, an agent's answer would
     itself be held for an ask.
   - The resume's seam has no marker: `checkin.settled` cannot be cleared in the act's commit (ST-3); `tick` must clear it in
     a commit of its own, and a resume after a crash in between finds the held row gone (`gate.held_act_gone`), harmless.

## Open questions and choices marked

`CHOICE[C33]` (repeat: the first answer; refusals not kept), `CHOICE[C74]` (an answer not kept: empty output on a repeat),
`CHOICE[C37]` (one hold per act, before the act), `CHOICE[C28]` (only the Gate spends a settled answer and keeps the held
act), `CHOICE[C29]` (bind before an effect leaves, spend after). No OPEN point changes this module.

## Invariants not tested here

- **GA-5, GA-9 after a crash between bind and outcome**: `effect::journal` is a stub in this copy (`gate.not_built`), so the
  path "intent written" ends refused; the bind of a resumed act's answer with an intent is built and not run. G7's.
- **GA-10 at `call_port`**: built; no test drives a body that calls a port on an unjoined copy (G3's test covers the verb).
- **GA-1 for a paid act** (the hold's commit before the act's): needs a rooted vault with a machine profile and a line.
- **GA-2 inside a threaded host**: the pins hold; the order (`&mut Gate`) is what makes the second judgement final.

## Lifted

Nothing. The test bench follows G4's start-A recipe (`fold.rs` tests) and G2's `install_active`, written again here.

## For the lead

- **`core_body::part_b`**: declare its notion modules `pub(crate) mod` (at least `people`, `secret`, `replica`), then
  replace each route's refusal in `call/hands.rs` with the call it names (gate-g6-16).
- **The merge of the core's declaration**: `tables::core_declaration` does not yet carry `part_a::effects()`,
  `part_a::kinds()`, `part_a::purposes()`, `part_b::effect_decls()`, nor the words of part A, part B, `judge`, `commit`,
  `fold` and `call`. Without them `put_together` refuses the core (`pack.unknown_reference`: `memory.content`). The test helper
  `merged_core` adds them; the lead's merge must.
- **Words** to join into `crate::words::words()`: `call::words::words()` (six, under `gate.`).
- **G7 (`tick`)**: on `checkin.settled`, call `resume_held` for a go and `drop_held` otherwise, then clear the marker in a
  commit of its own; a due job enters `run` with `Origin::Job`. **G7 (`effect`)**: `journal` is called with the act's header,
  its outside requests and its hold; a resumed act's answer is bound in the same commit (`bind`), to be spent with the outcome.
- **G6-open**: what a test of `call` needed from `open`: the merged core declaration; `set_kinds`; the first commit's rows
  (the Store's copy row, the core's catalogue row, Setting's first commit, the first person, Grant's first Grants at
  `log_place()`); packs installed active; `build_verb_table`; `Folded::from_rows` (start C) or the rooting commit through
  `fold_run` then `Folded::at_open` (start A); then `Gate::from_parts` with `bodies`, `compiled` and `signing_key` set by hand.
- **Fixed types**: see trial point 6. A field "notes" in `Receipt`, an end for a hold, "intent written" in `CallAnswer`, a
  signer per `ActDraft`, the caller's `Proved` in `ActContext`, the scope value and chain in `CoreFacts`.
- **Commit door (G5)**: refuse a plan whose signed act the fold refuses, or return the outcome, so that no caller can land it
  as "applied" (found above).
- Outside crates added: none.

## Size

- Code: `call.rs` 665 lines, `call/held.rs` 202, `call/hooks.rs` 116, `call/nested.rs` 110, `call/sign.rs` 58,
  `call/hands.rs` 86: 1,237 lines with comments. Tests: `call/tests.rs` 759 lines, 17 tests.
- Last `nice -n 10 cargo check -p core-gate` after a touch of `call.rs`: 10.4 s. Last `nice -n 10 cargo test -p core-gate`
  after a touch: 12.3 s; the crate's 155 tests run in 2.0 s, the 17 of `call` in 0.5 s.

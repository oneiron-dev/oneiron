# A made answer its taker never hears: the lines read

The page of `a_made_answer_its_taker_never_hears.rs` beside it. Row `a-made-answer-its-taker-never-hears-is-shown`
found the fault: the serving host let a made answer go as it SENT it, so one lost reply of a look lost the answer. Row
`a-made-answer-is-let-go-when-its-taker-says-it-holds-it` mended it. The lines below are read at `rebuild` f4d952766
with that mend on it.

## The rule

A made answer is let go when its taker says that it holds it, never because it was sent.

- Until that word, every look of the call that asked is handed the same output and the same receipt (11). A look is the
  same call told again (9): nothing runs, leaves or is charged again.
- The word lets the answer go (19, 20). The turn does not wait for it, and does not fail by it.
- With no word the answer stays in the serving host's memory, and is written nowhere, until the bound of 64 asks is
  reached. Then an answer that was handed over goes before any ask that was not (4).

## The lines read, in order

1. `hosts/home/src/native/builder_program.rs:66`: each ask of a builder by programs is `answer("program", NOW)`.
2. `hosts/home/src/native/mod.rs:890-925` (`answer`): it waits on `ports::ask` (906); a `Failed(why)` ends the turn
   as `"{operation} was not answered: {why}"` (924).
3. `hosts/home/src/native/ports.rs:703-739` (`ask`): the first telling of `model.attempt.free.unkept` under the step's
   name (`attempt::drive`, 733; `attempt.rs:282-294`), answered `Held`.
4. `hosts/node/src/native_serving.rs:289-335` (`admit_send`, `keep_ask`): the request leaves through this host's port,
   and an `Ask` is kept for the act that asked (326); at most 64 of them (42). Where there are as many, one that was
   handed over goes first (320).
5. `core/core-gate/src/call/waiting.rs:46-56` (`WaitingAct::handed`): the inner act's answer that is not kept is written
   once and "handed to this act's next run": "kept for one hand-over and no longer; ... never for a repeat of either
   call".
6. `core/core-gate/src/tick/markers.rs:434-512` (`inner_acts_decided`): in the pass that resumed the inner act, the tick
   runs the act again (`run_again`, 496) and takes its receipt alone (508-509). That run is the Gate's one hand-over.
7. `hosts/node/src/program.rs:663-675`, `native_serving.rs:415-428` (`Tap::call`): the run's output is kept in the
   serving host's memory (`keep_output`, 358).
8. `hosts/node/src/lib.rs:1037-1048` (`Host::tick`): the run's receipt is kept beside it (`keep_receipts`,
   `native_serving.rs:365`).
9. `core/core-gate/src/call.rs:1321`, `1739-1824` (`repeat`): a look before that run is answered `Held` (1784); after
   it, an answer its verb does not keep is `Done` with an empty output (CHOICE[C74], 1806-1818).
10. `hosts/node/src/door.rs:2357-2372` (`door_call`): beside that verb's `Done` with an empty output, or its `Held`, the
    door writes `native` = `NativeServing::told`.
11. `hosts/node/src/native_serving.rs:374-392` (`told`): once the act ended with its output and receipt, each look is
    handed both (385-389), and the `Ask` is marked as handed over (390). It stays: the reply may be lost.
12. `hosts/home/src/native/ports.rs:167-227` (`Seats::told`): a reply that does not come is `Told::Lost` (178).
13. `hosts/home/src/native/ports.rs:754-778`: a look every 250 ms; a lost look `continue`s: "a lost look says nothing of
    the ask" (776).
14. `hosts/home/src/native/ports.rs:795-813`: a `Done` look reads `made` and `output_raw` from `native` alone
    (`Evidence::End`, 806).
15. `hosts/home/src/native/attempt.rs:87-92`, `295-311` (`drive`): both halves deliver, once one look more told the same
    receipt (`confirmed`, 302); "A missing half is terminal" (88, 310).
16. `hosts/home/src/native/ports.rs:743-752` (`why`): a `Done` without them is "the ask ended with no answer to hand
    over" (748); `Asked::Failed` (815).
17. `hosts/home/src/native/mod.rs:528-543` (`deliver`): "native: the turn did not end whole: {why}" (543).
18. `hosts/door-client/src/connection.rs:220-278`, `282-298`, `365-400`: how a reply is lost outside a test. The
    harness sets no `AnswerWait`; the watch beside a request shuts it when the path answered no beat for
    `SILENT_AFTER` (10 s: 78, 397), and the call ends `path_silent` with `left`: "the request left" (286).
19. `hosts/home/src/native/ports.rs:684-699` (`says_taken`, called at 817): the attempt delivered (15), and a thread of
    its own says the taker's word.
20. `hosts/node/src/door.rs:2335`, `2368-2370`, `native_serving.rs:394-401` (`let_go`): beside the Gate's own answer to
    this caller (10), the word lets go an `Ask` that was handed over, before `told` says what is kept of it: nothing.

## The taker's word

- Its form: one look more. The ask is told again, the same `verb`, `place`, `args_raw` and name, proved by the same key
  over a challenge of its own, with `"taken": true` beside `call`. The Gate compares the same request, so it answers the
  repeat that it is (9) and changes nothing.
- Its answer, and that of every later look: `done`, with `native: null`.
- It is said once the attempt took the answer (15, 19), and never before. An attempt takes no answer that says the model
  failed: no word is said of that one, and the bound takes it.
- Told by another key it is another request: the Gate refuses it (`gate.call_id_reused`), and nothing is let go.
- A `taken` that is no `true` or `false` does not read: the door refuses the line, and nothing is let go.
- Lost on its way it costs memory alone: the entry is the first that the bound takes.
- A harness older than the word never says it: the bound cleans up. To a serving host older than the word it is a look
  like any other: that host's door reads no `taken`, and refuses nothing for it.

## Which loss lost the answer

- One reply of a look (`losing_one_reply_of_a_look_and_the_native_turn`): it was LOST, and is KEPT now. `told` removed
  the `Ask` as it handed it over, so the next look was `Done` with `native: null` (9, 14), and the turn ended on
  "native: the turn did not end whole: program was not answered: the ask ended with no answer to hand over". Now the
  next look is handed the same answer (11, 13), after three lost replies as after one
  (`losing_three_replies_of_looks_in_a_row_and_the_native_turn`).
- The tick's run before the look (`losing_the_ticks_run_before_the_look_and_the_native_turn`): KEPT, before the mend and
  after it. The harness hears its first telling's answer only once the run has landed, so no look hears the run (6); the
  run's output and receipt wait in the serving host's memory (7, 8), the first look is handed them (11), and the next
  ask tells what the program did.

So the hand-over that lost the answer was the serving host's (11), at a look, and not the Gate's (5, 6), at the run.

## Whether the request had left when the answer went

Yes. The stand-in model was asked through the host's port and answered; the tick's run made the answer, and its receipt
(`Applied`) is in the lost reply beside the output. The Gate keeps no output of it for a repeat (5, 9), and a second ask
would be a second send. So the one that is made has to be kept until its taker holds it.

## How the fault was pinned, and how it turned

As the tree pins a known fault elsewhere: a green test that asserts the day's answer and turns round with the mend
(`packs/pack-model-routing/NOTES.md` "pinned as today's behaviour by ..."). The test of the one lost reply asserted the
exact words of the turn's end. With the mend it asserts that the turn ends whole and that the program in the answer ran
once. What it asserts of the lost reply is what it asserted before.

## Seen beside it, and not mended here

Two other replies end a turn when they are lost, by the lines alone: no test here loses them. Neither lets the answer go
at the serving host.

- The look that confirms the receipt (15): `drive` hears no `Done`, delivers nothing, and the turn ends on the words of
  16, the same as the fault's.
- The first telling of the ask (3): the attempt is closed with no wait to look at, and the turn ends on "no answer came
  for the ask" (751, 755-757).

# A made answer its taker never hears: the lines read

The page of `a_made_answer_its_taker_never_hears.rs` beside it (row `a-made-answer-its-taker-never-hears-is-shown`,
read at `rebuild` 627c4697b; at 2b3205570 every line below stands where it is named but those of
`hosts/node/src/lib.rs`, 8 lower there: `Host::tick` 1037-1044). No line of the Gate, the serving host or the harness
was changed.

## The lines read, in order

1. `hosts/home/src/native/builder_program.rs:66`: each ask of a builder by programs is `answer("program", NOW)`.
2. `hosts/home/src/native/mod.rs:890-925` (`answer`): it waits on `ports::ask` (906); a `Failed(why)` ends the turn
   as `"{operation} was not answered: {why}"` (924).
3. `hosts/home/src/native/ports.rs:686-723` (`ask`): the first telling of `model.attempt.free.unkept` under the step's
   name (`attempt::drive`, 716; `attempt.rs:282-294`), answered `Held`.
4. `hosts/node/src/native_serving.rs:285-318` (`admit_send`): the request leaves through this host's port, and an `Ask`
   is kept for the act that asked (310); at most 64 of them (40).
5. `core/core-gate/src/call/waiting.rs:46-56` (`WaitingAct::handed`): the inner act's answer that is not kept is written
   once and "handed to this act's next run": "kept for one hand-over and no longer; ... never for a repeat of either
   call".
6. `core/core-gate/src/tick/markers.rs:434-512` (`inner_acts_decided`): in the pass that resumed the inner act, the tick
   runs the act again (`run_again`, 496) and takes its receipt alone (508-509). That run is the Gate's one hand-over.
7. `hosts/node/src/program.rs:663-674`, `native_serving.rs:385-403` (`Tap::call`): the run's output is kept in the
   serving host's memory (`keep_output`, 343).
8. `hosts/node/src/lib.rs:1029-1036` (`Host::tick`): the run's receipt is kept beside it (`keep_receipts`,
   `native_serving.rs:350`).
9. `core/core-gate/src/call.rs:1321`, `1739-1824` (`repeat`): a look before that run is answered `Held` (1784); after
   it, an answer its verb does not keep is `Done` with an empty output (CHOICE[C74], 1806-1818).
10. `hosts/node/src/door.rs:2352-2363` (`door_call`): beside that verb's `Done` with an empty output, or its `Held`, the
    door writes `native` = `NativeServing::told`.
11. `hosts/node/src/native_serving.rs:361-376` (`told`): once the act ended with its output and receipt, the `Ask` is
    removed (370) and handed over in this one reply; every later reply gets `null` (364). The serving host's own one
    hand-over, at a look.
12. `hosts/home/src/native/ports.rs:167-227` (`Seats::told`): a reply that does not come is `Told::Lost` (178).
13. `hosts/home/src/native/ports.rs:736-761`: a look every 250 ms; a lost look `continue`s: "a lost look says nothing of
    the ask" (759).
14. `hosts/home/src/native/ports.rs:778-799`: a `Done` look reads `made` and `output_raw` from `native` alone
    (`Evidence::End`, 789).
15. `hosts/home/src/native/attempt.rs:87-92`, `295-311` (`drive`): both halves deliver; "A missing half is terminal"
    (88, 310).
16. `hosts/home/src/native/ports.rs:726-735` (`why`): a `Done` without them is "the ask ended with no answer to hand
    over" (731); `Asked::Failed` (798).
17. `hosts/home/src/native/mod.rs:528-543` (`deliver`): "native: the turn did not end whole: {why}" (543).
18. `hosts/door-client/src/connection.rs:220-278`, `282-298`, `365-400`: how a reply is lost outside a test. The
    harness sets no `AnswerWait`; the watch beside a request shuts it when the path answered no beat for
    `SILENT_AFTER` (10 s: 78, 397), and the call ends `path_silent` with `left`: "the request left" (286).

## Which loss loses the answer

- One reply of a look (`losing_one_reply_of_a_look_and_the_native_turn`): LOST. The reply that carried `made` and
  `output_raw` (11) is lost after its look landed; the next look is `Done` with `native: null` (9, 11, 14), and the turn
  ends on "native: the turn did not end whole: program was not answered: the ask ended with no answer to hand over".
- The tick's run before the look (`losing_the_ticks_run_before_the_look_and_the_native_turn`): KEPT. The harness hears
  its first telling's answer only once the run has landed, so no look hears the run (6); the run's output and receipt
  wait in the serving host's memory (7, 8), the first look is handed them (11), and the next ask tells what the program
  did.

So the hand-over that loses the answer is the serving host's (11), at a look, and not the Gate's (5, 6), at the run.

## Whether the request had left when the answer went

Yes. The stand-in model was asked through the host's port and answered; the tick's run made the answer, and its receipt
(`Applied`) is in the lost reply beside the output. The serving host let the answer go as it handed it over (11), and
the Gate keeps no output of it for a repeat (5, 9). The request left, the act was done, and nobody holds its answer.

## How the fault is pinned, and why

As the tree pins a known fault elsewhere: a green test that asserts today's answer and turns round with the mend
(`packs/pack-model-routing/NOTES.md` "pinned as today's behaviour by ...", `packs/pack-web-access/NOTES.md` "pins
today; it turns round with G78"). The file's head says "pins a known fault; a mend changes these asserts", and each
test's first comment says what it found. Not `#[ignore]`: no run would show the day it turns. Not a red test: it would
redden every run while the fault is known, and the row asks for green at the head. Not `#[should_panic]`: any panic of
the set-up would pass it. The asserts name the exact words of the turn's end and the reply that carried the answer, so
a mend of the hand-over (the Gate's rule or the serving host's) turns them red, and whoever mends it changes them
knowingly.

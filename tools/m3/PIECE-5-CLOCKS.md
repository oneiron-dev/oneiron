# The list of changes of M3's pre-registered checks

One dated line for each change of a check that counts toward M3 (tools/m3/pieces.sh): what changed, why, the row. Below
each line, the readings it was judged by. (Row m3-paired-clocks-shown-in-the-papers; the Orchestrator's condition on q151.)

- 2026-12-09, landed at ae7fe8fb55, row m3-piece-5-clocks-are-paired: tools/m3/talk_turn_plan_flat.sh and
  tools/m3/talk_other_verbs_flat.sh take their clock from the paired pass (tools/m3/paired_pass.py) instead of the stage
  clock. Two vaults stand at once: the old side is filled through the stages and the new side stays at the smallest stage.
  Each call is made in both, pair after pair, and judged by the median of its paired ratios (old / new). The writes of
  talk_other_verbs_flat run in order on both sides in lockstep (paired_steps), 60 pairs a call. WHY: the host's load leaves
  the clock. A stage after a stage measured the load as much as the room (the stage clock read red at load 21 to 35 and
  green at 19 on one head), while a pair takes the load on both of its sides alike. KEPT: the same calls, the same stage
  sizes (0, 2000 and 6000 turns; 64 is the first stage of talk_turn_plan_flat), answers of one size (a call whose answers
  differ between the sides is red), BOUND 1.5. The stage medians are still printed beside each pair's line, named but not
  judged. Nothing changed in core/ or hosts/.
- 2026-12-09, row hole-reply-budget-with-the-door-start: tools/m3/every_kit_door_start_keeps_its_turn.sh's stub finds
  the door's start in the first call's reply in either of the product's two shapes: as a second text after the reply's
  own (a reply within the budget, as before), or inside the one first text of a reply that comes in parts, on its first
  line after the part's words. WHY: the product changed. A first reply over the budget with the start now comes in parts
  whose first is ONE text alone within the budget, the start inside it (tools/m2/reply_budget.sh read red, 'part 1 is not
  one text alone'). KEPT: everything the check asks. The start is given once, at the first call. The second reply holds
  none. The seat's room holds ONE start turn of the door's, by the seat, and no second one. Nothing else changed.
- 2026-12-09, row m3-move-in-ssh-form-holds-the-door-start: tools/m3/move_in_ssh_form.sh reads both forms in one state.
  The host A form's MCP session is held open after its people_read until the ssh form's has answered and ended (the
  hold of tools/m3/kits_ssh_form.sh; it is the session's own, so it holds for an entry that names no room too), for the
  mcp case, the short list and the second machine; the turn the move's start line opened is ended by the kit's hook
  line 2 through ssh before them; the two bodies are compared whole, each with its own door session (a door start names
  its own where a first start shows what was carried). WHY: the first form's door start kept its turn in the seat's
  room between the two calls, and an open hook start in the seat's key folder is the ssh form's own harness's start
  (m3-hooked-seat-gets-one-start) but not the host A form's: the check read red on the head with both forms answering
  as designed. KEPT: the same bytes from both forms for every kit it names. Nothing changed in core/ or hosts/.
- 2026-12-09, row m3-hook-start-flat-clock-is-paired: tools/m3/hook_start_flat.sh takes every clock from the paired pass
  instead of the stage clock, as talk_turn_plan_flat.sh does. Two vaults stand at once. The old side is filled through
  the stages (400 turns and 64 notes of each kind, then 3000 and 3000) and the new side stays at the smallest. At each stage
  both sides make the stage clock's runs; their medians are printed, named and not judged. Then every clocked call is
  made in both, pair after pair. A first hook start and a page of the room are paired as the stage clock's run (paired_steps,
  60 pairs): the session's own start, then the page as the first call of an MCP session of its own while the start's turn
  is open. The session's opening and the turn's end stay outside the clock, as before (paired_steps takes that prep now,
  as paired_pass did). Each part of the start and the common word's find are paired 100 times in one session a side. WHY:
  the stage clock read red by the host's load alone (a3: 1.79x and 1.84x at load 19 to 22). KEPT: the same calls, the same
  stage sizes, BOUND 1.5 on the first start and the page, the parts printed and not judged, answers of one size (counts of
  lines, turns and items, as before; a pair whose sizes differ is red). One page (64) of fresh turns of the Owner's goes to
  the new side at the later stage: a first start's recall grows one line a run of the lead's (9 to 13 lines, then 13), and
  the old side's fill set it back to 9 in the stage clock. The new side's room then holds 464 turns of the Owner's, not 400. Nothing changed in core/ or
  hosts/.

## Both readings, side by side, at one commit: ae7fe8fb55 (rebuild's head where the clocks landed)

All four were read on the build host on 2026-12-09 between 00:13 and 00:31 JST, one after another. Each is written as read.
The OLD stage clock is each check's script as it stood just before the clocks row (git show 8b4981216:tools/m3/<check>,
the same files as at 05bddbb24). It was run from an uncommitted copy against the same head's program and kept out of
the tree. The PAIRED clock is the check as it stands at ae7fe8fb55.

| check | clock | reading | load (1 min, start to end) |
|---|---|---|---|
| talk_turn_plan_flat | old stage clock (64 to 6000 turns, 5 runs a stage) | GREEN: hook end 0.026 to 0.028 s (1.06 times), a page of the room 0.026 to 0.027 s (1.07 times) | 20.2 to 11.5 |
| talk_turn_plan_flat | paired (6000 beside 64) | GREEN: hook end 1.17 (60 pairs; 0.0299 s old, 0.0257 s new; 152/152 bytes), a page of the room 1.16 (100 pairs; 0.0259 s, 0.0222 s; 61381/61381 bytes) | 11.0 to 12.5 |
| talk_other_verbs_flat | old stage clock (0 to 6000 turns, 5 runs a stage) | RED, 6 calls over 1.5: post an answer 1.59, post in a thread 1.72, head.move 1.52, read replies 1.68, read span 1.76, read turn_models 1.54; within: post with a quote 1.48, session.close 1.36, post once_for 1.11, ask_again 1.42, post a retry 1.39, read thread 1.40 (stage medians 0.015 to 0.027 s at 0 turns, 0.025 to 0.039 s at 6000) | 11.5 to 11.0 |
| talk_other_verbs_flat | paired (6000 beside 0, 60 pairs a call, answers of one size on both sides) | GREEN: post an answer 1.27, post in a thread 1.31, post with a quote 1.31, session.close 1.25, post once_for 1.32, head.move 1.23, ask_again 1.30, post a retry 1.25, read thread 1.22, read replies 1.17, read span 1.15, read turn_models 1.24 | 12.5 to 9.5 |

What a reader of the move should see: the paired clock reads every call of both checks within 1.5. Its ratios are not 1.0,
though. They lie between 1.15 and 1.32 for reads and writes alike, session.close included. So the old vault is about a
quarter slower on every call, whatever the call reads. That is a cost of the vault's size, not of the room's length, and
the bound does not judge it. The old stage clock read talk_other_verbs_flat red at a load of 11, the lowest of the four
runs.

## hook_start_flat, both readings side by side at one commit: ced4d15e3 (rebuild's head, the program both read)

Both were read on the build host on 2026-12-09, one after the other: the old one from 01:47 to 02:00 JST, the paired
one from 02:01 to 02:08 JST. The OLD stage clock is the check as it stood at ced4d15e3 (git show
ced4d15e3:tools/m3/hook_start_flat.sh and .py), run from an uncommitted copy, kept out of the tree. The PAIRED clock is
the check of row m3-hook-start-flat-clock-is-paired. Both ran against the same program, built from ced4d15e3; the row
changes only tools/m3.

| clock | reading | load (1 min) |
|---|---|---|
| old stage clock (400 to 3000 turns, 5 runs a stage) | GREEN: a first hook start 0.267 to 0.305 s (1.14 times), a page of the room 0.051 to 0.067 s (1.30 times); parts 1.16 to 1.46 times, headers 64 1.56 and oldest 256 cut 400 1.82 ("part grows", not judged); the common word's find 5.63 times (not bounded) | 58.9 at 400, 59.5 at 3000 |
| paired (3000 beside 400, answers of one size on both sides) | GREEN: a first hook start 1.20 (60 pairs; 0.219 s old, 0.177 s new; 13/13 lines), a page of the room 1.20 (60 pairs; 0.038 s, 0.032 s; 64/64 turns); parts 1.04 to 1.22 (100 pairs each; headers 64 1.13, oldest 256 cut 400 1.22); the common word's find 3.80 (not bounded); the control at 400 beside 400: 1.00 and 1.07, parts 0.96 to 1.04 | 58.3 to 50.7 at 400, 26.9 to 15.1 at 3000 |

What a reader of the move should see: both clocks read green this time, at a load near 59, the highest of these readings.
The stage clock is still the load's clock, though. In the same paired run, the old side's own stage medians (named, not
judged) read the first start at 0.253 s at 400 turns and 0.192 s at 3000 (0.76 times) while the load fell from 57 to 28.
That is the stage clock reading the load, not the vault. The pair at 400 beside 400 reads 1.00 and 1.07, so the pass
itself is even. At 3000 the old vault is about a fifth slower on the start, the page and every part alike (1.04 to 1.22),
as on the talk checks above. Only the common word's find grows with the notes (3.80). The check prints it and leaves it to
m3-find-common-word-flat-after-a-write.

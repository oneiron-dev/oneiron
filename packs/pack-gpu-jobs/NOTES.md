# pack-gpu-jobs: notes (the fan-out, Wed 2 and Thu 3 Dec 2026; the first build, three mend runs and eight short runs)

Three numbers, measured at the end of the eleventh run on the builders' machine: `cargo check -p pack-gpu-jobs`
after a warm one-line edit **1.2 s** (one measurement, load 50 to 60) | the pack's tests **28.9 s** by
`tools/test_change.py` (one run at load about 19: build 0.2 s, run 28.7 s; 63 unit tests and ONE binary of 76 doors
through the base host; a 77th door was added after that measurement) | **8,200** lines of Rust, 3,625 of them tests
(the budget tool's count of 8,179 and 3,604 before the 77th door, plus its 21 lines; the run added 80 lines of code
and 292 of tests).

The numbers before it: three numbers, measured at the end of the tenth run on the builders' machine (load about 19): `cargo check -p
pack-gpu-jobs` after a warm edit **0.7 s** (one measurement) | the pack's tests **19.8 s** by
`tools/test_change.py` (one run: build 0.2 s, run 19.6 s; 62 unit tests and ONE binary of 68 doors through the base
host) | **7,828** lines of Rust, 3,333 of them tests (the budget tool's count; the run added 27 lines of code and
188 of tests).

The numbers before it: three numbers, measured at the end of the ninth run on the builders' machine (load about 27): `cargo check -p
pack-gpu-jobs` after a warm one-line edit **0.8 s** (one measurement) | the pack's tests **34.6 s** by
`tools/test_change.py` (one run: build 3.5 s, run 31.1 s; 62 unit tests and ONE binary of 62 doors through the base
host, the door with the 257 MiB output most of it) | **7,613** lines of Rust, 3,145 of them tests (the budget
tool's count).

The numbers before it: three numbers, measured at the end of the eighth run on the builders' machine (load about 40): `cargo check -p
pack-gpu-jobs` after a warm one-line edit **7.5 s** (one measurement under that load; 0.5 s at load 12 to 17 in the
run before) | `cargo test -p pack-gpu-jobs` **18.9 s** by `tools/test_change.py` under that load (one run; 62 unit
tests and ONE binary of 59 doors through the base host; the doors alone 6.7 to 8.4 s in four runs of `cargo test`;
with the sixtieth door, the 257 MiB output, the doors take about 35 s) | **7,412** lines of Rust, 3,047 of them
tests (the budget tool's count before the output in stretches, which adds about 90 lines of code and 50 of tests).

The numbers before it: three numbers, measured at the end of the seventh run on the builders' machine (load 12 to 17): `cargo check -p
pack-gpu-jobs` after a warm one-line edit **0.5 s** (one measurement) | `cargo test -p pack-gpu-jobs` **2.1 s** by
`tools/test_change.py` (one run; 62 unit tests and ONE binary of 57 doors through the base host; the doors alone
1.8 to 2.0 s in three runs) | **7,304** lines of Rust, 2,972 of them tests (the budget tool's count).

The numbers before it: three numbers, measured at the end of the sixth run on the builders' machine (load 12 to 23): `cargo check -p
pack-gpu-jobs` after a warm one-line edit **2.8 s** (one measurement) | `cargo test -p pack-gpu-jobs` **4.1 s** by
`tools/test_change.py` (one run; 62 unit tests and ONE binary of 54 doors through the base host; the doors alone
3.4 to 4.1 s in two runs) | **7,175** lines of Rust, 2,893 of them tests (the budget tool's count).

The numbers before it: three numbers, measured at the end of the fifth run on the builders' machine (load 13 to 33): `cargo check -p
pack-gpu-jobs` after a warm one-line edit **0.6 to 1.8 s** (three measurements) | `cargo test -p pack-gpu-jobs`
**1.8 to 5.9 s** by `tools/test_change.py` (three runs; 62 unit tests and ONE binary of 51 doors through the base
host; the doors alone 1.6 to 4.6 s) | **7,016** lines of Rust, 2,805 of them tests (the budget tool's count).

The numbers before it: three numbers, measured at the end of the fourth run on the builders' machine (load 25 to 70): `cargo check -p
pack-gpu-jobs` after a warm one-line edit **1.9 s** | `cargo test -p pack-gpu-jobs` **2.9 s** by
`tools/test_change.py` (60 unit tests and ONE binary of 44 doors through the base host; the doors alone 2.7 s) |
**6,491** lines of Rust, 2,545 of them tests (the budget tool's count).

The numbers before it: three numbers, measured at the end of the third mend run on the builders' machine (load 16 to 47): `cargo check -p
pack-gpu-jobs` after a warm one-line edit **1.2 s** | `cargo test -p pack-gpu-jobs` **3.0 s** (9.7 s with the build) by
`tools/test_change.py` (60 unit tests and ONE binary of 40 doors through the base host; the doors alone 2.8 s) |
**6,208** lines of Rust, 2,388 of them tests (the budget tool's count). The second mend run measured 0.48 s, 3.8 s
and 6,000 lines at load 13 to 15; the first build 1.15 s, 6.5 s and 5,411 lines under load 37 to 45.

**How this branch stands.** The pack's fourteen pure modules (whether an order fits a machine, who starts first and
where, what follows an end, the decider, the pinned workload, the quote, the step, the write-off, the billing) were
first committed as signatures and filled by two other builders on branches of their own, by the lead's split of
the work; both branches are merged here, and no `todo!()` is left. Their unit tests stand at the foot of the
module files. Before the merges the doors were run against throwaway bodies (never committed) to find the faults
of the pack's own body, and then against the real bodies as those branches stood.

No core file was changed. `CORE-CHANGE-REQUESTS.md` holds the requests GPU-N1 and GPU-N2 of the mend runs, GPU-N3
of the tenth run (an envelope of more than one row), GPU-N4 of the eleventh (whether a held fill still waits) and GPU-N5 of the fourteenth (the request a kept fill was started with); every other need this pack met is one its brief lists by its
id (below).

## A stop has a kind (Tue 22 Dec 2026): graceful or force

`gpu.order.cancel` and the operation `gpu.scope.stop` name the kind of the stop at the END of their forms, and may
leave it out: then it is graceful, and the bytes are the ones from before the kinds. `CancelArgs` and `ScopeKey` stay
as they were for the callers that build them; the body reads `CancelRequest` and sends `ScopeStop`, which are those
forms with the kind behind them. A kind this pack does not know does not read. It is never taken for a graceful one.

**The rule** (`src/stop.rs`, values in and values out; the base host's tick reads the same one). The strongest kind
asked for is in force: `StopKind` is ordered, so a repeat changes nothing, a graceful request after a force changes
nothing, and a force takes the place of a graceful stop at the next pass. A graceful stop of a resumable workload
first sends `Signal::Checkpoint` once; the stop follows a complete checkpoint newer than the request, or the job's own
grace counted from the signal, whichever is first. The grace is the one in the unit's pinned spec (`pin::grace_ms`): a
scope form this pack does not read has no grace here, and its stop follows at the next pass. No key and no power is
new: whoever may cancel may ask for either kind.

**The record** is the order's `gpu.cancel` row, which `gpu.order.read` shows as `cancelled`: the strongest kind asked
for, the moment the workload was told to write, the latest complete checkpoint newer than the request, the strongest
stop sent to the scope and not refused there (`sent`: no proof of an end) and, written with the attempt's end and
never before it, the kind that ended the job (`ended_by`; none when it ended by itself). A stored row reads only when
its bytes are the ones its form writes, so the row leaves out what is not known: a row from before the kinds reads on,
as a graceful stop with nothing more known. The verbs answer `CancelSeen`, the same fields with none left out, because
an answer is read by the order of its fields.

**What the scope tells.** `gpu.scope.look_up` may answer the state and behind it what else the scope knows of the key:
the strongest stop it put to the unit, and the latest complete checkpoint. A scope that answers the state alone is
served on: the row then says what was sent, and no checkpoint is recorded.

**Until the unit is seen empty** the attempt has no end, and its device and its hold stay taken. A force is asked at
every pass until then, a graceful stop at every pass that sees the unit running. The base host's tick does the same
for its own units: what the backend refused is put again at the next tick, and a stop whose grace has passed with the
unit still there is put again as a kill.

Not built, and why:

- The base host's own scope (`linux-scope.host`) hands no signal to a unit and is told of no checkpoint: there is no
  agreed way between a unit and its host for either. A resumable job there has its grace once and is then stopped, and
  its record names no checkpoint after the request. The row that gives the unit such a way fills `told.checkpoint`.
- A resume is a new order whose arguments name the recorded checkpoint. Nothing places one by itself.
- PACK.md says nothing of the kinds: its bytes are part of the pinned declaration.

Doors: `tests/gpu_stop_graceful_and_force.rs`, a program of its own.

## The fourteenth run (Thu 3 Dec 2026): a create that left is judged by what it was asked with

A mend run on the second reading of the thirteenth run: one HIGH (money), one MED, two LOW.

**The HIGH, as checked in the code.** The reading says the rent that runs again after the Owner's yes is handed the
KEPT terms of its first run and finds them stale past `gpu.quote.valid_ms`. That is not how the core answers: the
provider's quote entry only reads, and a fill whose entry only reads leaves no kept fill (the contract's
`CoreCalls::fill_outcome`), so the quote is READ AGAIN on that run. With a provider whose terms are fresh, a yes
eleven minutes late left the box standing (tried through the base host). The loss the reading describes is real
all the same whenever the quote read again differs from the one the create was asked by: the provider's price
moved, the Owner changed `gpu.rent.keep_output_ms`, or a provider hands on terms it keeps. The rent then refused
its own box (`gpu.quote_short`, `gpu.amount_not_the_quote` or `gpu.quote_stale`), wrote it with its let-go owed,
and the loop took it down unused with the whole amount spent. The rule now (`src/body/renting.rs`, `wanted` and
`quoted`, the flag `left`): a create that left is judged by what it was asked with. The provider rented by the
terms it was handed for the amount the frame held, so the time check and the comparison of the amount are skipped;
only a check that says the box is NOT WANTED writes the let-go owed (the order gone or closed, another box for the
attempt, the attempt taken, the account no longer named for the line). Door, red before (let-go owed, one request
down): `held_create::a_held_create_that_left_on_a_slow_yes_after_its_quote_moved_has_its_box_with_no_let_go_owed_and_no_request_takes_it_down`.
The same fault elsewhere: `rent` is the only body that reads a kept fill before its own checks.

**The MED is NOT DONE: need GPU-N5.** The row of a create that left after a hold takes its end from the quote of
the run that reads the answer, later than the end the provider was asked with by the time the yes took. The asked
end is not at hand there: the core tells no request of a kept fill, the quote is read again, the provider's answer
(`RentState`) carries no end, and nothing of a run that waits is applied, so no row can be written before the ask.
What this means until the core gives it: such a row overstates the box's life by the Owner's delay. The provider
still ends the box at the asked end by itself. A box written up is written lost at the first look-up that says it
is not there; a box whose create's outcome is not known is asked again for that delay longer than it need be, and
the rule of the row's end (`may_be_let_go`) waits that much longer.
No door: one that asked for the equal end would be red.

**The two LOW.** The two words of the core in `serving.rs` stay text (the contract exports neither) and now say
that the `held_launch` doors are their guard. The stand-in provider's create that asks is declared an outbound
send, one way (it was declared a delete to make the core ask).

## The eleventh run (Thu 3 Dec 2026): a mark stands for one wait; a create that left is taken; a let-go deletes

A mend run on the second reading of the tenth run, by the ruling on each line. Every door named here was red on the
code before its mend.

**The mark of a held request stands for ONE wait** (`src/body/placing.rs`, `boxes_looked_up`). The mark
(`gpu.box_down`) was read as standing until the box's row was written, and its moment `at` nowhere. Two faults of
that one rule: on the provider's word `gpu.rent_delete_failed` the loop sent a request at every pass while a mark
stood (held, each left one more ask: four asks after three passes in the door); and after the Owner's no, an ask he
never answers, or a request that left on his yes and did not take with no word from the provider, the mark stood
for good and the box was never asked to go again. The rule now: the mark stands for the wait of
`gpu.rent.down_again_after_ms` counted from `at`. So long the loop sends NOTHING, on the word as well; past it ONE
new request is sent, and a held one writes its mark over the old one in the same batch. Doors
(`tests/gpu_jobs/box_marks.rs`): `the_word_that_a_delete_failed_sends_nothing_while_the_mark_of_a_held_down_stands_and_the_owners_yes_sends_one_request`,
`a_held_down_the_owner_said_no_to_is_asked_again_once_after_the_marks_wait_and_not_before`,
`a_held_down_that_left_on_the_owners_yes_and_did_not_take_is_asked_again_once_after_the_marks_wait_with_the_providers_word_or_without`,
`a_held_down_the_owner_never_answers_is_asked_again_once_in_each_wait_of_the_mark_and_never_inside_one`. The door of
one ask through four passes (`money.rs`) now runs inside the mark's wait.

What this costs, said plainly: the core ends no ask by a wait of its own, and the loop cannot tell an ask the
Owner has not answered yet from one he refused (it keeps a held request without waiting on it, and
`CoreCalls::fill_outcome` tells only of a fill THIS act started). So an ask he leaves unanswered gains ONE new ask
in each wait of the mark, never more, and never one inside a wait; a yes to several of them sends as many requests
for the one box (a provider takes a second delete of a box as gone or not there). The need GPU-N4 asks the core for
what would close this; one line for the lead.

**A create that left is always taken** (`src/body/renting.rs`, `rent` and `wanted`). MONEY: the held create of
`gpu.box.rent` was bound to the order's own row, which is written once, so a cancel between the ask and the Owner's
yes did not end it; and the rent that waited ran its own checks again BEFORE it took the create's answer, so a
closed order, emptied accounts, a moved quote or a second rent refused it with no `gpu.box` row and the hold given
back: a box billed that no row knew. Two changes. (1) The create is bound to the order's `gpu.open` row instead:
the ONE row that a cancel, any other close and the order's erase take away (the order's row changes with none of
them but the erase), so a yes to a create whose order closed sends nothing. (2) `rent` reads
`CoreCalls::fill_outcome` of its create first. A create that left is taken whatever the checks say by then: the
box has its row, the rent ends done, the amount held is spent on the box that was made; a box the checks no longer
want is written with its let-go owed, and the placing loop takes it down after the word on its create. Doors
(`tests/gpu_jobs/held_create.rs`):
`a_held_create_whose_order_was_cancelled_between_the_ask_and_the_owners_yes_is_not_sent_and_the_rent_ends_refused`,
`a_held_create_that_left_on_the_owners_yes_has_its_box_row_though_the_rents_own_checks_refuse_by_then_and_the_loop_lets_the_box_go`
(the accounts emptied between the ask and the yes: a change no row carries). Not proved by a door of its own: two
held rents of one attempt (the second takes its create, finds the first's box standing and is written with its
let-go owed, by the same path). The row of a box taken this way names the moment of the rent's second run as its
end and no rate: the end and the terms the create was asked with are not at hand there.

**A dropped or refused held launch is no missing scope** (`src/body/serving.rs`, `launched`). The core's word
`gate.envelope_changed` (the workload's row changed before the Owner's yes) writes no attempt: the next pass
launches and asks again. The Owner's no (`gate.ask_denied`) ends the attempt at zero seconds as `gpu.stopped`, the
pack's word for an end by a person's word, which the after rule never tries again. Both were written
`gpu.no_scope`, and a withdraw closed a placed order. Doors (`tests/gpu_jobs/held_launch.rs`):
`a_held_launch_the_core_dropped_for_a_changed_row_ends_no_attempt_and_the_order_stays_placed_and_the_next_pass_asks_again`,
`a_held_launch_the_owner_said_no_to_ends_its_attempt_stopped_by_his_word_and_not_for_a_missing_scope`.

**Both let-gos are of the class of deleting items** (`src/declaration.rs`). `gpu.box.let_go` and
`gpu.unknown_box.let_go` send the delete of a rented machine and its disk; they were declared reversible work. A
provider's own entry that takes a box down is one way and of the class of deleting items, so the Owner's one yes
to a member's let-go did not cover the request it sends. The door of the one yes
(`money::a_members_let_go_whose_frame_names_the_boxs_row_is_one_ask_and_one_down_under_the_owners_one_yes`) now runs
against the stand-in whose entry is declared so; the stand-in shaped to fit is gone.

**A port call that names a row it is not shown is refused** (`src/body/mod.rs`, `Call::call_of`): it was sent
unbound. New word `gpu.port_row_not_shown`. Door: `body::tests::a_port_call_that_names_a_row_the_act_is_not_shown_is_refused_and_does_not_reach_the_core`.

**The twin looked for in the serving loop, and found safe.** `serving::launched` also runs its own branches (a
cancel, the start window, the machine's switch, the pin, the fit) before the launch's call when a pass runs again
after a held launch. A held launch that LEFT on the Owner's yes after a cancel therefore starts a workload under an
attempt that the same pass ends as stopped. Nothing is left running: the serving pass stops every running key
whose attempt is settled and has the scope forget it. The door
`held_launch::a_held_launch_that_left_on_the_owners_yes_after_a_cancel_is_stopped_at_the_scope_and_forgotten_and_the_order_ends_cancelled`
pins that rule (it was green before it was written: a pin, not a mend). The other branches (the switch turned off,
the pin, the fit) end the attempt the same way and are stopped by the same sweep; they have no door of their own.
What stays untrue for at most one pass: the attempt's row says zero seconds while the workload ran until the stop.

Not done in this run: the decider's `choose` still names no row (a door needs a decider stand-in whose entry
asks, and none exists yet); `tests/gpu_jobs/gate.rs` is still 865 lines (the new doors went into three files of
their own, and `money.rs` went from 914 to 879 lines).

## The tenth run (Thu 3 Dec 2026): every call that may be held names the row it is made from

A short mend run for the twins the ninth run named. The rule: a call that may be held names the row whose content
goes into its request. The ninth run bound a box's `gpu.rent.down`; this run binds the other calls of the two ports,
through one helper (`body::Call::call_of`, which `ask` and `ask_port` use): a bound envelope of ONE row at the
version the act read, or none where no row's content goes into the request.

| the call | the row it names | why that row |
|---|---|---|
| `gpu.unknown_box.let_go`: `gpu.rent.down` | `gpu.unknown_box` | the account and the provider's name of the box are read from it; a report rewrites it |
| `gpu.box.quote`, `gpu.box.rent`: `gpu.rent.quote`, `gpu.rent.up` | `gpu.order` | the order's request and cutoff make the ask, the terms and the end |
| the serving loop: `gpu.scope.launch` | `gpu.workload` | most of the launch is the pin; a withdraw or a pin again rewrites the row |
| the serving loop: `signal`, `stop`, `output`, `look_up` of an attempt; `stop` and `forget` of a settled key | `gpu.attempt` | each names the attempt's key, read from that row; both loops and the Owner's write-off rewrite it |
| the serving loop: `look_up` of a placement past its window | `gpu.placement` | the key is read from it |
| the placing loop: `gpu.rent.look_up` of a box | `gpu.box` | as the box's `gpu.rent.down` |
| `stop` and `forget` of a key no placement knows; `describe` | none | the key is the scope's own word in this pass; no row's content goes into the request |
| the decider's `choose` | none | its facts are read from several rows and none of them names the others ("A decider at three slots" below) |

What was learned on the way, each seen in a door and not read from a page:
- The Owner's OWN call is never held, whatever the filler's entry declares: a held fill needs a caller who is asked
  (a member, a job). The doors of a person's verb therefore call as a member the Owner gave the verb's power.
- The core ends a held fill of an ERASED order by itself, bound or not. The order's row is written once (`place`),
  so its erase is the one change that reaches it: the binding of the rent's calls follows the rule, and no door can
  tell it from the unbound call. The door of the rent pins the sentence (an erased order makes no box, the rent that
  waited ends `gpu.no_such_order`) and says so in its comment.
- A launch is made from THREE rows (the workload's pin, the order, the placement) and the contract's envelope names
  one (need GPU-N3, below). The launch names the workload's row, the one a verb rewrites; the order's and the
  placement's rows are written once and go by the order's erase, which the core covers as said.
- One yes covers a bound fill below it only when the entry is of the held act's own class AND the caller's frame
  names the row (`ActInput::binds`). A member's `gpu.box.let_go` whose frame names the box's row is one ask and one
  request; with no row named a second ask stands (and sends nothing unasked).

Doors, each run red before and green after (the log of the red runs is in the run's hand-in):
- `money::a_held_down_of_an_unknown_box_whose_row_changed_between_the_ask_and_the_owners_yes_ends_envelope_changed_and_nothing_is_sent`
  (a whole report writes the box gone between the ask and the yes; unbound, the request was sent);
- `gate::a_held_launch_whose_workloads_row_changed_between_the_ask_and_the_owners_yes_ends_envelope_changed_and_starts_nothing`
  (a withdraw between the ask and the yes; unbound, the launch was sent);
- `gate::a_held_signal_whose_attempts_row_changed_between_the_ask_and_the_owners_yes_ends_envelope_changed_and_is_not_sent`
  (four signals held, the attempt ends at its maximum, then the yes; unbound, the four were sent to a workload that
  had ended). ONE door for the four calls that name the attempt's row: the stop, the fetch of an output and the
  forget go through the same helper and have no door of their own;
- `money::a_members_let_go_whose_frame_names_the_boxs_row_is_one_ask_and_one_down_under_the_owners_one_yes` (the
  ruling on a person's let-go: it stays bound; red when the frame names no row, a second ask stands then);
- `money::a_held_down_whose_box_the_owner_then_lets_go_himself_ends_envelope_changed_at_his_yes_and_one_request_was_sent`
  (the edge of the mark: an ask can stand with no mark; green before as well, it proves the ninth run's rule that
  every act which writes a box's row takes the mark away);
- `held_create::a_held_create_of_a_box_whose_order_was_erased_between_the_ask_and_the_owners_yes_is_not_sent` (green
  unbound as well, as said above).

NOT proved by a door: the binding of `gpu.rent.quote` (a stand-in's read entry is not held), and of the stop, the
fetch and the forget (one door, by the ruling).

The mark after the Owner's yes (the line the eighth and ninth runs left open): NOT closed, and the core's new
`CoreCalls::inner_outcome` does not close it. It tells an act of an inner VERB that the SAME act started before a
hold; `CoreCalls::fill_outcome` tells the same of a port fill. The loop's held request is a fill that an EARLIER
pass started (each firing is an act of its own), and the pass does not wait on it, so that one held request does
not stop the whole pass. Neither call hands a later pass the answer. The mark therefore still stays after the yes
until a look-up says gone or the port's word says the delete failed. The pack's notes, pins and needs name no
MR-12, and nothing was built on it.

Left for a next run: a held launch has no mark as a box's held request has, so while its ask stands a later pass
may ask again (each a new ask; none sends anything unasked). Not counted by a door in this run.

Found, seen and NOT mended (it wants a ruling): ONE standing ask for a box does not hold on the port's word
`gpu.rent_delete_failed`. With a mark standing and the provider saying that word, every pass sends another request,
each held as well and bound to the same unwritten row: in a throwaway run (not committed) one ask became two and
three in two passes, and the Owner's yes to all sent three requests. The loop cannot tell "the marked request still
waits" from "it left and failed", since it is not handed the answer of a held request (the open line above). A
request to take a box down is safe to repeat, so what it costs is asks, not money.

## The ninth run (Thu 3 Dec 2026): the Down is bound to the box's row; the held mark is a row of its own

A short mend run for one line the eighth run left open. Two rules met. The first: a call that may be held names
every row whose content goes into its request. Every field of the loop's `gpu.rent.down` is read from the box's row
(`account`, `resource`, `up_told`), its fill may be held for an ask (a filler's entry that asks), and its call named
no row: a yes that came after the box's row had changed still sent the request. The second: the act that is told
"held" marked that same row (`LettingGo`, the moment, `down_held`), so a call bound to the row would have ended
refused at every yes, by the mark itself.

The mend, by the ruling: the mark is a row of its own, the new kind `gpu.box_down`, keyed `<box id>/` beside the
box and written where the box's row stands (`forms::BoxDownRow { at }`, `renting::down_held`). The kind `gpu.box`
declares it erased with the box (`kinds::OF_A_BOX`, the mechanism an order's six kinds use). The call of
`gpu.rent.down` is bound to the box's row at the version the act read (`renting::taken_down`, a bound envelope of
one row), for the loop and for a person's `gpu.box.let_go` alike. The act that is told "held" does not write the
box's row and expects it as read. The placing loop reads a box with a mark as letting go, whatever its row's state
says: it sends no request after the wait, sends one at once on the word `gpu.rent_delete_failed`, and leaves the
box's row unwritten while the provider shows the box. Every act that writes a box's row takes the mark away in the
same batch (`renting::down_mark_gone`: the loop, a person's let-go, a report that lands a create): the held request
leaves no more once that row is written, and a mark left behind would stop the loop's next request for nothing.
The field `down_held` of the row `gpu.box` is gone; `downs` and `down_at` stay on the box's row and are written only
by an act whose request was answered.

Doors (`tests/gpu_jobs/money.rs`), each red with its part of the mend taken out:
- `a_held_down_whose_boxs_row_changed_between_the_ask_and_the_owners_yes_ends_envelope_changed_and_nothing_is_sent`
  (the provider ends the box by itself, the look-up writes it gone, then the yes: the held request is dropped with
  `gate.envelope_changed` and the provider counts no request; with the call unbound the request was sent);
- `a_down_held_for_an_ask_stands_as_one_ask_for_its_box_through_four_waits_and_the_owners_yes_sends_it_once` (the
  eighth run's door, now reading the mark's row and the version of the box's row, which must stand unwritten from
  the ask to the yes; with the mark written on the box's row it is red);
- `an_erase_of_a_box_takes_the_mark_of_its_held_down_with_it` (a scan of every stored row of the pack's kinds whose
  key begins with the box's id, the pack switched off; without the declared link the mark's row is left).

What this changes for a person's let-go: its `gpu.rent.down` is bound to the box's row too. When the filler's entry
asks and the Owner's yes to the let-go did not carry the box's row, the core may ask once more for the bound
request; a caller that names the box's row in its frame's bound rows gets one ask (proved by a door of the tenth run).

What was left, and is mended by the tenth run (above): the same shape in three other calls. `gpu.unknown_box.let_go` reads its request from the row `gpu.unknown_box` and names no row; `gpu.box.rent`
and `gpu.box.quote` read the order's request from the row `gpu.order` and name no row; the serving loop's calls of
`gpu.scope` read the order's and the workload's rows and name none. What the eighth run said of the mark stands:
the loop is not handed the answer of a held request, so after the yes the mark stays until a look-up says gone or
the port's word says the delete failed.

## The eighth run (Thu 3 Dec 2026): the loop's look-up names the box's place; one standing ask per box

A short mend run after the second reading of the filler of `gpu.rent` through its door with this pack's real loop,
and after the ruling on a held request, and the lift of the output's ceiling. Three lines mended.

**1. The look-up named no place (heavy).** Checked in the code first, and it was this pack's fault. The placing loop
is a job at the vault's level. Its two look-ups (`src/body/placing.rs`: the one of a create told "not confirmed" and
the one of every other box) were built by `Call::ask_port`, which names no place, so the fill was judged at the
loop's own place. The vault's level contains no place of the world, and a provider keeps its account and its own row
of a box at such a place: a real filler found no account and refused before any read. The loop dropped the refusal
(`let Ok(told) = .. else { continue }`). So in a real vault no asked box was written up, no box that was letting go
was written gone, and a failed delete was never asked again, neither on the word nor after the wait. The request to
take a box down did name the place (the seventh run): only the reads were wrong.

The mend: `Call::port_beside` (`src/body/mod.rs`) builds a call of a port for the thing whose row it is handed, and
names the place where that row stands when the act is the pack's own; `taken_down` and both look-ups use it. Every
call of `gpu.rent` by the loop for a box now goes to the box's own place. The call sites, each looked at:
- `placing.rs`, the look-up of a `CreateNotKnown` box: CHANGED (names the box's place).
- `placing.rs`, the look-up of every other box: CHANGED.
- `renting.rs` `taken_down` (the loop's first request, its request on the word, its request after the wait; a
  person's `gpu.box.let_go`): named the place for the loop already; now through the same helper. A person's call is
  judged where it was made, as before.
- `renting.rs` `quoted` (`gpu.rent.quote`) and `rent` (`gpu.rent.up`): a person's own acts (`gpu.box.quote`,
  `gpu.box.rent`), judged where they are called; no loop calls them. Not changed.
- `renting.rs` `let_go_unknown` (`gpu.rent.down` for an unknown box): the Owner's own act. Not changed.
- The calls of `gpu.scope` by the serving loop (`serving.rs`) and of `gpu.decide` by the placing loop name no place.
  They are about a machine or a choice, not about a box, and this run did not change them. Whether a filler of
  `gpu.scope` keeps rows at a place of the world, and would then be missed the same way, was NOT checked in this
  run: one line for the lead.

Door, red with the place taken out: the test provider (`tests/gpu_jobs/rent_filler.rs`) now answers a look-up and a
request to take a box down only when the fill is judged at a place that contains its row of the box, and refuses
`rent-stand-in.no_account_here` otherwise, as a real filler does.
`money::the_loops_look_up_names_the_boxs_place_so_a_provider_that_answers_only_where_its_account_stands_is_reached_and_the_box_is_settled`:
asked, up, letting go, the word of a failed delete, the second request, gone. Without the place eight doors are red
(the two of this run and six older doors of the look-up), each because the box stays `Asked`.

**2. One standing ask per box (middle; the ruling).** A request to take a box down whose fill is held for an ask was
written as a request that went out (`downs` counted, `down_at` set). With the box still shown, the loop sent another
after each wait; each was held as well, and the ask the Owner had not answered gained a twin at every wait. Measured
by the door before the mend: five open asks after four waits.

The mend (the ninth run moved the mark off the box's row into a row of its own, above; what follows is how the
eighth run left it): the row `gpu.box` gains `down_held: bool` at its end (left out when false). A held request marks the row
(`renting::down_held`), is NOT counted in `downs` (it did not go out; when it runs later on the Owner's yes the
row still does not count it, since the loop is not handed its answer) and keeps its moment. While the row is marked
the loop sends no request after the wait. It still sends one on the port's word `gpu.rent_delete_failed`, which
proves that an earlier request ran; a person's own `gpu.box.let_go` still asks. The mark goes when a request is
answered (`renting::down_sent`) or the look-up says the box is gone. Door, red before:
`money::a_down_held_for_an_ask_stands_as_one_ask_for_its_box_through_four_passes_of_its_marks_wait_and_the_owners_yes_sends_it_once`
(named so since the eleventh run, which lets the mark stand for one wait only)
(a provider whose entry that takes a box down asks: `rent_filler::provider_whose_down_asks`).

What the mark cannot tell, and what follows: the loop keeps a held request without waiting on it (a waiting loop
would place nothing for the whole vault), so it is never handed that request's answer. After the Owner's yes the
request runs; the loop learns of it only from the look-up: `Gone` settles the box, the word of a failed delete sends
another. A provider that still shows the box up after the yes and never gives the word is NOT asked again by the
loop, since the mark still stands: a person's let-go asks, and the box ends at the end its provider enforces by
itself. A refused ask leaves the box the same way. One line for the lead. (MENDED in the eleventh run: the mark
stands for one wait, and the loop then asks again once.)

**The rule of landing 61, checked.** A request to take a box down may be held, and every field of it (`key`,
`account`, `resource`, `up_told`) is read from the box's row. Its call names NO row: `call_port` is handed no bound
envelope. It was not changed in this run, because the two rules meet: a fill bound to the box's row ends refused
once that row changes, and the ruling above writes the mark on that same row in the act that was told "held". To
name the row, the mark has to lie in a row of its own beside the box. One line for the lead, who rules.

**3. An output comes home in stretches (the ceiling is lifted).** `OUTPUT_BYTES_CEILING` (256 MiB) is gone. It was
written for a bound on an act's staged sum, which the core no longer has; one staging takes 64 MiB at most. Read in
the code first: the loop staged an output with ONE staging of its whole length, so by the core's bound on one staging
an output between 64 and 256 MiB could not be staged either (read, not run: no door had bytes that large).
`brought_home` (`src/body/serving.rs`) now asks the scope for stretches of at most 64 MiB (`OUTPUT_STRETCH_BYTES`;
`ScopeOutputAsk` had `from` and `len` already), checks each stretch's length, stages each by itself, counts the hash
of the whole over the stretches with the running file hash of the contract's base and compares it with the stated
hash once all are home: one stretch at a time is in working memory. The STORED row `gpu.output` (`OutputStored`)
keeps the parts' hashes at its end, left out for an output in one part, and uses every part; the form the read verbs
answer (`OutputRow`) is unchanged, since a part's hash opens nothing. `gpu.output.read` reads across the parts
(`orders::read_across`); a stretch past the end is refused with the core's own word, as before. Door, red with the
old ceiling put back (no output came home):
`gate::an_output_above_256_mib_comes_home_whole_in_stretches_and_a_read_across_two_of_them_answers_its_bytes`
(257 MiB, five stretches, a read across the first two, the last bytes, a stretch past the end). It takes about 30 s
on the builders' machine, most of it the scope's test stand-in making and hashing the bytes: the one door of the
pack that is not cheap. The stand-in makes such an output when asked (`scope_filler::generated`), since a row cannot
hold it.

What is not built of it: a staging the core refuses (a full disk: `store.staging_not_written`) is handed on as it
is, so the pass ends refused and what EARLIER passes brought home stands; outputs that came home earlier in the SAME
pass are fetched again at the next pass. No door proves the full disk (a test cannot fill one). An output that is
fetched in several passes is not built either: the whole output comes home in one act or not at all. For a filler of
`gpu.scope`: `gpu.scope.output` is now asked in stretches and must answer exactly `len` bytes from `from`.

**Owed, not started (no minutes left).** The gap a hooking pack named: its hook before the placing verbs sees the
order's words and not where the order may land. Owed: either a read verb that answers the offers an order may land
on, or a list of offers to leave out in the order's args that the placing keeps. Nothing between the choice and the
send may be held, so the chosen machine is not told to a hook.

**The later landings, checked once.** A put again replaces a row's sources: no row of this pack is put with a
source (no draft names one), so no put again drops one. No pin or note of this pack waited for the pack tap, a
caller's named rows or a resumed inner act's answer; need GPU-N1's first half is as it was. No test row holds text
shaped like a key or a token (the doors are green under the scan on every save).

Lines of Rust of this run: 146 added and 54 taken out in `src/`, 129 added and 5 taken out in the tests.

## The seventh run (Thu 3 Dec 2026): a delete that was never asked again

A short mend run for ONE line of the second reading of the filler of `gpu.rent` (`rented-machine-providers`, its
line HIGH `src/gce/body.rs:366`), from the offerer's side. The line was checked in the code first, and it was a fault
of this pack: `taken_down` (`src/body/renting.rs`) wrote every answer of a `gpu.rent.down` other than gone or not
there, a refusal included, as "letting go", and the placing loop (`src/body/placing.rs`) from then on only looked
such a box up. A look-up that showed the box up fell through to "nothing changes". The box billed to the end it was
asked with, and its kept disk after it; nobody asked again. The old fake provider's case "termination is asked again
until confirmed" (the brief's section 3) was lost with it.

**The mend.** A box that is letting go and that its provider still has is asked to go again by the placing loop:
after the wait of the new Setting `gpu.rent.down_again_after_ms`, counted from the box's last request, when the
look-up shows it up; at once when the look-up answers `Refused` with the port's new word `gpu.rent_delete_failed`
(the filler's page gives no word for a failed delete at a look-up today: the word is the offerer's, published in
the names page, for a filler to answer). A person's own `gpu.box.let_go` of such a box sends one request at once, as
it did. Every request is counted on the box's row (`downs`, and `down_at`, the moment of the last), the loop's and a
person's alike, and goes as the first went: the loop's own act at the place of the box's row, and a fill held for
an ask leaves the box letting go. No count settles a box: only the provider's "gone" does.

**The number.** `gpu.rent.down_again_after_ms` is 120,000 today: four cadences of the loops. A provider's delete
runs for tens of seconds, so the pass after a request still finds the box up while its delete runs, and a request
then would be a second delete of one box. Four cadences let one delete end before the next is asked; a delete that
did not take costs two minutes of the box's rate for each try. The key is normal, not risky: it moves no money by
itself and opens nothing.

**The twin.** A box that is letting go and that its provider stopped by itself (the look-up's `TakenAway`: the box
is down, its disk kept) was written lost at that look-up, so its delete was never asked again and the kept disk
billed on. It is the same fault at the box's end, which is where the loop's own let-go usually falls. Such a box
now stays letting go and is asked again after the wait, like a box that is shown up. Looked at and not the same
fault: the Owner's let-go of an unknown box (he is shown the box, and by the lead's earlier ruling only his verb
asks); the serving loop's stop of a key no open order knows (asked at every pass while the scope lists the key).

Three doors, each red before its mend and green after:
`money::a_box_whose_delete_the_provider_refused_and_still_shows_up_is_asked_to_go_again_after_the_wait_and_not_before_and_gone_settles_it`
(red: one request for ever, the box letting go for ever),
`money::a_look_up_that_says_the_last_delete_failed_and_a_persons_own_let_go_each_ask_a_box_that_is_letting_go_again_at_once`
(red: the look-up's refusal wrote the box lost),
`money::a_box_that_is_letting_go_and_that_its_provider_stopped_with_its_disk_kept_is_not_written_lost_and_is_asked_to_go_again_after_the_wait`
(red with the twin's arm taken out: the box was written lost).

A request whose fill is HELD for an ask: by the rule of this run a second ask was held beside the first, one for
each wait. The eighth run mends it (one standing ask per box, above). Not built: a bound on the requests (the
ruling: nothing is settled by a count of tries).

Lines of Rust of this run: 68 added and 18 taken out in `src/`, 80 added in the tests.

## The sixth run (Thu 3 Dec 2026): three lines of the second reading of the sweep's report

A short mend run. Each line was checked in the code first; all three were faults.

**1. A box the vault gave up on, which a report then shows.** The report counted every `gpu.box` key as known,
also a row that is lost or gone, which no loop looks at again. A create told not confirmed and then written off by
the Owner is `Lost` with its let-go owed and no word on its create: the placing loop skips it for good, and a sweep
that showed its box left it "to its own loop". A report is the provider's own word that a box it shows STANDS. A lost
row whose let-go is owed, of the reporting provider and account, now reads its create as sent (`up_told:
Some(true)`) and takes the provider's name of the box from the report; the placing loop's next pass sends the owed
let-go once. A box whose row is gone, or lost with nothing owed, stands past what the vault believed: it becomes an
unknown box, shown to the Owner, and his verb lets it go (the verb refuses only a box a row still looks after).
Door: `money::a_box_written_off_on_a_doubt_that_a_report_then_shows_reads_its_create_as_sent_and_its_owed_let_go_goes_out_once`.

**2. "Letting go" that never ended.** After the Owner's let-go of an unknown box that the provider took without
saying "gone", the row stayed in letting go for as long as a sweep showed the box, and the verb then sent nothing.
The state is now `LettingGoSince { since, still_shown }`: `since` is the moment of his first request, and a later
report that still shows the box sets `still_shown`: the request did not take, and his verb asks again, one more
request for each call, asked as before. With no report since the last request the verb still sends nothing (the
request may yet take). The variant is added at the end of the state's enum; `LettingGo` alone is only read, from a
row written before, and no stored form lost a field.
Door: `money::an_unknown_box_still_shown_after_its_let_go_is_asked_for_again_by_the_owners_verb_and_the_state_says_since_when`.

**3. The label is the port's.** One text, equal on both sides, is what tells a box of the vault from a stray. A
report in which any label has not the form `forms::key_label` makes (`forms::is_key_label`: 52 characters of the
alphabet, the last one `a` or `q`) proves nothing about any box: the entry refuses it whole with the port's new word
`gpu.rent_label_malformed`, before any row is read or written. Before, a filler that reported labels of another form
made every box of the vault an unknown box, and the Owner's let-go would then have taken down a box in use.
Door: `money::a_report_with_a_label_of_another_form_is_refused_whole_and_no_row_changes` (a label of 40 hex
characters for the vault's own box beside a stray with a true label: nothing is listed, no row changes).

The three doors were run against the body as it stood before the mends (all three red) and after (green).

CHOICE (one line for the lead): lines 1 and 2 act on ANY report that shows the box, whole or not. A report that is
not whole still names the boxes it lists; `whole` is read only for what a report no longer shows. A provider with
more boxes than one report holds sends only reports that are not whole, and would otherwise never be heard.

The same fault elsewhere: the Owner's let-go of an unknown box used the same "known" (mended with the report). A
`gpu.box` row in `LettingGo` has no such dead end: the Owner's `gpu.box.let_go` sends a request at every call. The
serving side (`body/serving.rs`) was not read again in this run.

Not proved by a door: a report from a second provider that shows the label of another provider's lost box (the
body leaves that row alone; the stand-in has one provider).

## The fifth run (Thu 3 Dec 2026): a doubted create, the caller's key, one output by its name

Where this section and the four below differ, this one holds. A short run on the pack as landed: one line of the
second reading of the fourth run, and two forms a caller asked for. Old lines these stand for: none (the old engine
rented no box through a journal, and had no caller's key).

**A create that is not confirmed is a doubt, never "not sent".** The reading was right (checked in the code:
`UpTold` had one bool, the placing loop wrote `Some(false)` as gone, and so did the let-go). The core tells a
create in three ways: sent, failed, and not confirmed (it may have happened). A filler that followed the page told
the third as `sent: false`, and the box was written gone with no look-up and no request to take it down: a box that
may stand billed to its end. The mend, at the root (the port's form could not say the third):
- `UpTold` ends with `not_confirmed: bool`, left out of the bytes when false. `sent: true` is as before.
  `sent: false` alone is the filler's word that no box was or will be made: gone, nothing asked.
  `sent: false, not_confirmed: true` writes the box's state `CreateNotKnown` (a new last state) and leaves the word
  on the row out: a doubt is no word.
- For such a box the placing loop asks its provider's look-up at each pass with `up_told` left out, so that the
  filler answers on what the provider shows and never "gone" by silence. A box the provider shows is written up and
  its create is read as sent; a let-go that is owed goes out in the pass after, once. Every other answer changes
  nothing: the box stays for the Owner's `gpu.box.write_off` after the wait, as a create never told.
- A byte in the field's place that does not read is read as a doubt (the side on which a box is looked for).
- The look-up runs in the placing loop, which looks every box up (its cadence `gpu.loop.place_every` has the same
  default as the serving loop's); the serving loop names no operation of `gpu.rent`.

The same fault elsewhere: looked for wherever a word of three kinds is read as two. Two twins, both mended: the
rule "a box stands for this attempt" of `gpu.box.rent` did not know the new state (a second box beside a box that
may stand), and a definite word that comes after a doubt met a state the late-word branch did not turn back into
"asked". No twin on the scope's side: a launch whose answer is not known stays `Asked`, then `Unconfirmed`.

**By the caller's key, placing nothing.** A caller that had to learn whether its order stands, or cancel a run whose
placing was interrupted, could only place again: a cancel that starts work. `gpu.order.by_key` (a read, in the
member's preset) answers the order that stands under the key, as the read by id answers it, or nothing.
`gpu.order.cancel` takes the key in a last optional field: the order under the key is cancelled exactly as by its
id, and when none stands the call is refused with `gpu.no_order_under_key` and nothing is written. The id is one
function for the three verbs (the place of the call, the one the act is for, the key; the key's ceiling is checked
there). The pack keeps no row of a key with no order: a later place under the same key is a new order.

**One output by its name.** `gpu.output.read` with a name scanned and answered the order's whole manifest at every
stretch. It now reads that output's row by its key and answers its row alone beside the stretch. A stretch past the
end is the core's refusal (`gate.range_past_the_end`): one place for the rule, none written here.

**The sweep's report (the lead's added line).** The port `gpu.rent` had no operation by which a provider's sweep
could tell what stands under the vault's label ("there is no report verb"): a box no row knows was seen by nobody.
The port gains `gpu.rent.report`, which this pack fills itself (entry `gpu.box.report`), as it fills the word on a
create; the form is the filler's, byte for byte. The entry records and sends nothing. Only a provider that
`gpu.rent.accounts` names for the account is heard, in an act of its own. A box whose key's label a `gpu.box` row
knows is left to its own loop; any other becomes a row of the new kind `gpu.unknown_box` (ids, the provider's name
of the box, its status: no content). The Owner reads them with `gpu.unknown_box.list`, and only his
`gpu.unknown_box.let_go` takes one down: one request, declared as a loss of data with no copy, by the provider's
name of the box (no row holds such a box's key). A whole report that no longer shows an unknown box proves it gone;
a report that is not whole proves no absence, and no absence in any report changes a `gpu.box` row. The key on a
box is a label of 52 characters: the key's 32 bytes in base32 (`forms::key_label`, the one place for it).
CHOICE: "a row knows this box" is read from the keys of `gpu.box` wherever the act's view reaches, not cut to the
place of the call: a box that lies at another place must not be shown, and let go, as unknown.
Its door: `money::a_box_a_sweep_shows_that_no_row_knows_is_shown_to_the_owner_and_only_his_verb_takes_it_down_once_and_a_box_a_row_knows_is_left_alone`
(red before by itself: the operation and the verbs did not exist); the label's bytes:
`tests::the_label_of_a_key_is_its_32_bytes_in_base32_and_reads_back_as_the_key`.
A second door,
`money::a_report_of_a_provider_the_owner_did_not_name_for_the_account_writes_nothing_and_a_delete_the_provider_refuses_leaves_the_box_shown`:
the same report writes no row while the Owner has not named the provider for the account and is heard once he has;
a delete the provider refuses tells the Owner the provider's word and leaves the box shown. Not proved by a door:
that a pack named for the account is heard only in an act of its OWN (the stand-in has one provider).

Six tests of the three lines. Four doors were run red with the three mends taken out and green with them; the fifth is red by itself
before (the verb did not exist):
`money::a_create_told_not_confirmed_is_not_written_gone_and_a_look_up_that_finds_the_box_makes_it_up_and_an_owed_let_go_goes_out_once`,
`money::a_create_told_not_confirmed_whose_provider_shows_no_box_stays_for_the_owners_write_off_after_the_wait`,
`money::a_cancel_by_the_callers_key_with_none_standing_places_nothing_and_of_a_standing_order_ends_it_as_a_cancel_by_id`
(no order row, nothing held on the line; the id in the unread field names another order, which stays open),
`gate::by_the_callers_key_the_standing_order_is_read_and_another_member_with_the_same_key_reads_nothing`,
`gate::the_named_read_answers_one_outputs_stretch_with_its_row_alone_and_refuses_a_stretch_past_its_end`;
and the unit test of the bytes,
`tests::a_create_not_confirmed_and_a_cancels_key_stand_at_the_end_of_their_forms_and_are_left_out_of_the_bytes_when_absent`.
The door of a look-up proves that it was asked by what the box becomes; the stand-in's look-up is a read and keeps
no count, so the bytes of that request (the word left out) are read in the code, not asserted.

The file of the forms had grown past 930 lines with this run's forms (839 before it; the reading's last line): the
forms of the port `gpu.rent` stand in `src/forms/rent.rs` now (191 lines), unchanged, and `src/forms.rs` (754)
names them again, so that no path of a caller changed.

## The fourth run (Thu 3 Dec 2026): the word on a box's create

Where this section and the three below differ, this one holds. One heavy line, found by the second reading of the
port's filler and shared by the pair: A RENTED BOX COULD BE MADE AFTER THE VAULT WAS TOLD IT IS GONE. A provider's
pack journals its create when `gpu.rent.up` answers, and the Gate sends it after the act's commit. A
`gpu.rent.down` or a look-up before the create had left found no box at the provider, was answered `Gone` or
`NotThere`, the box was settled as gone here, and the create then left: a box that bills with nobody to delete it.

The mend, the offerer's half (old lines it stands for: none; the old engine rented no box through a journal):

- The port `gpu.rent` gains the operation `gpu.rent.up_told` (reach Inside), which THIS pack fills (entry
  `gpu.box.up_told`, reversible work, asked of nobody): a provider's pack hands on, from the outcome entry of its
  create, the core's word. The entry hears only the box's own provider in an act of its own
  (`cx.is_own_act_of(<the row's provider>)`), writes the word on the box's row (expected as read) and nothing
  else; a second word for a box already told changes nothing.
- Until the word came: no `gpu.rent.down` is sent and no look-up is read (so none is read as gone or not there).
  A let-go that is due (the Owner's `gpu.box.let_go`, the loop's rule, an order closed with no attempt) is OWED on
  the row (`let_go_owed`) and is sent, once, in the placing loop's pass after the word.
- The word "not sent": no box was made; the row is written gone and nothing is asked of the provider.
  NOT PASSED in one part: the amount of the rent stays counted as spent on the line. The Gate settled the hold in
  the rent's own commit (the needs G21 (gpu-6) and G103 (gpu-7) the brief lists: a paid request on the hold of its
  work); a later act of the pack cannot give a spent amount back.
- `RentDown` and `RentLookUp` end with `up_told: Option<bool>`, set from the row and left out of the bytes when
  absent: a provider answers `Gone` or `NotThere` for a key it finds nothing under on that word only.
- A word that never comes: after the time of `gpu.offer.stale_after_ms` the box's state is `UpNotTold`. Such a box
  still stands (no second box is rented for its attempt), nothing is asked of its provider, and silence settles
  nothing. The Owner writes such a box off with `gpu.box.write_off` (final, in no preset), as he writes off an
  attempt: not before the wait of `gpu.write_off.wait_ms` since the rent; nothing is asked of the provider and the
  box is written lost. Its let-go stays owed: should the word "sent" still come, the loop takes the box down.

The same fault elsewhere in the pack: looked for in `body/renting.rs` (the rent's own answer, the let-go),
`body/placing.rs` (the loop's look-up and let-go) and `body/serving.rs` (the scope's `NotKnown`). One twin: the rule
"a box stands for this attempt" of `gpu.box.rent` did not know the new state and would have rented a second box
beside a box whose word is out; it counts `UpNotTold` now. The scope's side has no twin: `NotKnown` never ends an
attempt by itself (it stays unconfirmed until the start window passed or the Owner writes it off).

Five doors in four tests, each red before the mend (`tests/gpu_jobs/money.rs`):
`money::a_let_go_that_comes_before_the_word_on_the_create_is_owed_and_nothing_is_sent_and_the_word_sent_releases_it_with_one_down`
(also: the state says that the word is out),
`money::the_word_not_sent_ends_the_box_and_no_request_to_take_it_down_is_sent`,
`money::a_second_word_for_a_box_already_told_changes_nothing`,
`money::a_box_whose_create_is_never_told_is_written_off_by_the_owner_only_after_the_wait_and_a_late_word_sent_still_takes_it_down`.
The stand-in provider hands the word on from a job
of its own, as a real provider does from its outcome entry; a test's verb says what the core tells. The older door
`money::a_rent_is_refused_for_an_attempt_that_is_not_the_orders_next_for_a_line_the_order_did_not_name_for_a_second_box_and_for_a_closed_order`
keeps its sentence and waits the passes the word takes.

Not done in this run: the lead's ruling on a let-go whose held ask the Owner refused (the box stays by his word).

## The third mend run (Thu 3 Dec 2026, after the second reading of the second mend run)

Where this section and the two below differ, this one holds. The reading named no heavy line, two middle ones and
three light ones; two forms of the port `gpu.rent` were added for its filler.

- A ROW THAT TWO ACTS WRITE IS WRITTEN ONLY AS IT WAS READ. Three rows of the pack have more than one writer:
  `gpu.attempt` (the placing loop, the serving loop, the Owner's write-off), `gpu.order_state` (the placing loop, a
  cancel, a write-off) and `gpu.box` (the placing loop's look-up and let-go, a person's let-go). Every write of them
  now expects the version of the row its act read, or no row (`Call::put_as_read` in `src/body/mod.rs`, the one place;
  the two first writes of an attempt keep their `Expected::Absent`). A batch built from a row another act changed
  meanwhile is refused whole by the Gate as stale: an end with its outputs is never written over with no end, an
  order a cancel closed is not opened again by a pass that read it open, and the scope is told to forget a key only
  on an end that stands in the vault.
  WHAT A REFUSED PASS COSTS: one cadence of its loop (30 s as shipped). Nothing of that pass lands, the states and
  placements of its other orders included, and the loop's next firing reads every row again BY ITSELF: no row and no
  hand repairs anything. A request the refused pass already sent (a look-up, a signal, a stop, a forget, a
  `gpu.rent.down`) is sent again by the next pass; each is safe to repeat under its key, so "one request" of the
  loop's let-go means one per pass that lands. A person's cancel, write-off or let-go that is refused as stale is
  called again.
  The rows with one writer carry no such expectation: `gpu.offer` (the serving loop of its own machine),
  `gpu.placement` (the placing loop, once, under `Expected::Absent`), `gpu.output` (the serving loop; a second write
  of an output is the same row), `gpu.order`, `gpu.cancel`, `gpu.workload` and `gpu.drain_clear` (persons' verbs),
  `gpu.open` (put once; deleting it twice is the same).
  Proof: the unit proof `body::tests::a_placing_pass_built_from_an_attempt_row_the_serving_pass_ended_meanwhile_is_refused_whole_and_the_end_and_the_output_stand`,
  on a real store (`core-store`, a dev-dependency only): the body's batch from a view of before the end is refused,
  the end and the output stand, and the next pass lands. It fails without the expectation (run once so). NOT PROVED
  by a door: the base host runs one act at a time, so no door makes two acts cross; and the crossing is proved for the
  placing loop's write only, the serving loop's four writes and the three verbs go through the same helper.
- THE PLACING LOOP DECLARES ITS LOSS: `gpu.loop.place` declares data with no copy, as `gpu.box.let_go` does for the
  same request under the same rule. What the Gate does with it, as read in the core and seen in the doors: at a call
  the judge reads of a verb's losses only money leaving and a secret leaving, so the loop's act still goes with no
  ask under the shipped defaults (`money::a_box_past_the_end_it_was_asked_with_is_let_go_by_the_placing_loop_with_one_request_and_a_box_in_use_is_not`
  and every door of the loops pass unchanged); at an upgrade a declaration that gains a loss is a widening, so a vault
  that holds the declaration of before is shown the new loss once.
- A CALLER'S KEY ANSWERS ITS OWN ORDER ONLY: `gpu.order.place` under a key that names a standing order with another
  workload, request or limits is refused with the new word `gpu.key_of_another_order`; the same arguments are
  answered the standing order, as before (the door of the caller's key).
- THE LET-GO RULE'S DOC says what its last arm does: once the end a box was asked with has passed it is let go
  whatever its attempt does, because its provider ended it at that moment by itself. The rule did not change.
- A let-go by the loop whose fill is HELD for an ask writes the box letting go and marks its row (the eighth run:
  one standing ask per box, with its door and a provider's stand-in whose `down` asks). LEFT: if that ask is refused
  the box is only looked up and stays up until the end its provider enforces by itself (`ends_at`), so the cost is
  bounded; whether a refused ask should put the box back to `Up` is the lead's word.
- THE PORT `gpu.rent` GAINED TWO FIELDS, each the last of its form and left out of the bytes when absent, so a filler
  built against the forms of before still reads and is still read: `RentUp.terms` (the terms `gpu.rent.quote`
  answered, handed on by `gpu.box.rent` in the same act; the filler rents by them and refuses with the port's new
  word `gpu.rent_terms_changed` when it no longer gives them, and the hold is then given back) and
  `RentTerms.kept_disk_rate`. A KEPT DISK COSTS UNTIL THE VAULT LETS IT GO: a disk that a stop keeps bills at the
  provider at that rate for as long as the box is not let go. The hold covers it: the kept time
  (`gpu.rent.keep_output_ms`) is inside the quoted span at the box's rate, and at the disk's rate where that is the
  higher; past the kept time the placing loop lets the box go. Port forms are postcard, which has no word for "no
  more fields": the reader of such a last field (`absent_at_the_end` in `src/forms.rs`) reads one that is absent, or
  does not read, as `None`.
  Proofs: the bytes of both forms with and without the fields, and the forms of before read back
  (`tests::the_terms_of_a_start_and_the_rate_of_a_kept_disk_are_left_out_of_the_bytes_when_absent_and_the_form_before_them_still_reads`);
  the amount with a kept disk (`quote::tests::the_quote_is_the_rate_times_the_whole_span`); the rent's door reads the
  handed terms at the provider's stand-in; and a provider that prices a class higher at the start than at its quote
  refuses with the port's word, makes no box, and the hold is given back
  (`money::a_provider_that_no_longer_gives_the_handed_terms_refuses_with_the_ports_word_and_the_hold_is_given_back`).
  NOT DONE: a door with a provider that names a kept disk's rate (the amount is proved by the quote's unit test only).

## The mend run after the second reading (Wed 2 Dec 2026)

A second reader found four heavy, ten middle and eight light lines. What this run changed, and what it did not:

- AN OUTPUT IS OWED UNTIL IT IS HOME. A fetch that did not answer (held, refused, done with no answer at hand, failed
  in passing) writes no row: the attempt has no end, the order does not
  close, and the scope is not told to forget the payload; the next pass asks again. Only bytes of another length or
  hash are `gpu.output_mismatch` for good. A stop that answers an end writes no end either: the look-up of the next
  pass brings the outputs home first. Door: `gate::an_output_whose_fetch_does_not_answer_...`. SINCE THE EIGHTH RUN
  an output of any length comes home, in stretches of 64 MiB (above); the 256 MiB of this line is gone.
- AN UNCONFIRMED ATTEMPT IS LOOKED UP AT EVERY PASS until the scope can tell; a look-up that errs changes nothing.
  The after rule runs for an attempt that was unconfirmed and ended after all. A launch whose answer is not known
  stays `Asked` through its start window and is then unconfirmed: it never ends as `gpu.never_started` on one "not
  known", so a pin with `retry_safe: false` is not tried again on it. Door: `gate::an_unconfirmed_attempt_is_looked_up_...`.
- AN OFFER HAS AN AGE. `gpu.offer.stale_after_ms` (normal; 60,000: two cadences, the old
  `jobs.status.stale_after_steps` of two job steps): an older offer is a gone machine's, `gpu.machine_not_ready`,
  and nothing is placed on it. A placement no machine took for that long ends at zero seconds as
  `gpu.start_window_passed` (the old `DispatchClose::StartWindowPassed`), written by the placing side only while no
  attempt row stands, and by the serving side when it meets the placement late: the same stamp (`PlacementRow::at`,
  `OfferRow::seen_at`) against the act's moment on both sides, no count. Door: `gate::nothing_is_placed_on_a_machine_whose_offer_is_older_...`.
  A LIMIT: two machines whose clocks differ by more than the window can both write attempt n (one launches, one
  takes back); the serving pass then stops a key that still runs under an attempt that has an end (door:
  `gate::a_key_that_still_runs_under_an_attempt_the_placing_side_took_back_...`).
- SENTENCE 6: the door holds a third order's `gpu.open` row in the line before the erase.
- `gpu.box.rent` reads from the rows that the order is open, that the frame's line is the order's `rent_from`, that
  the attempt is the order's next and its last one ended, and that no box stands for it (`gpu.not_the_orders_line`,
  `gpu.box_stands`). A let-go by hand is not refused for ever: a box whose order closed with no attempt of its
  number, or that is past the end it was asked with, is let go. A box asked for is not lost on one "not there"
  before that end.
- A stop the scope refuses leaves that attempt; the pass goes on. `gpu.offer` has ONE writer, the serving loop: the
  Owner's clear writes a row of `gpu.drain_clear` (an eleventh kind), which the loop reads into its offer. The
  serving pass walks `gpu.open` and each open order's last placement; the ranked orders are found in a map.
- `gpu.order.read` answers the order's outputs at the END of `OrderSeen`; `gpu.output.read` answers a stretch of
  one output's bytes (it did before). `gpu.scope.filled_by` is RISKY (six risky keys).

NOT DONE in this run, each with its reason:

- EVERY LAUNCH, STOP, RENT AND LET-GO OF A LOOP AS A NESTED CALL (the lead's ruling). The loops still launch and
  stop inside their own act. The nested call was built and run (the verbs read their place from the input's frame,
  the pack asks the powers of its own verbs); what the Gate answers today is need GPU-N1 in
  `CORE-CHANGE-REQUESTS.md`: on a vault with no row of the Owner's about asking, the nested launch from the pack's
  own job is HELD for an ask, and after the Owner's yes it ends refused with `gate.nested_act_held`, because the
  launch's own fill of `gpu.scope` is held in turn. Nothing launches by itself. Why the first build moved the effects
  into the loop's act: its commit says a nested launch "would be judged at the job's place and could not" write
  where the order lies; that reason does not hold (a verb that reads its place from the frame is judged there). The
  true blocker is the ask.
- NO LOOP LETS A BOX GO: the let-go is a nested call of `gpu.box.let_go` (one-way, data with no copy), which waits
  on the same need.
- SENTENCE 3's door still reopens after the attempt row is committed: no door of the test set-up closes a vault
  between a fill of a port and the commit of the act that called it.
- The four keys no code reads (`gpu.rent.overflow_after_ms`, `gpu.machine.drain_clear_by`,
  `gpu.session.renew_lead_ms`, `gpu.decide.asks_per_hour`) and the dead code (`selection`, `billed_ms`,
  `overrun_ms`, `renew_due`) stand as they were. The loops' class (reversible work, `Undo::Unstated`) and what
  `gpu.machine.list` shows outside the vault's place wait for the lead's word.

What the mend run measured (on the builders' machine, under load 35 to 46): `cargo test -p pack-gpu-jobs` 9.7 s by
`tools/test_change.py` (62 unit tests and ONE binary of 31 doors; the doors alone 2.7 to 4.9 s). A done rent leaves
no hold: the line counts the whole amount of the FRAME as spent, not the quote (`money.rs` asserts held and spent
each); what a box cost is still G21.

## The second mend run (Wed 2 Dec 2026, after the second reading of the mend run)

Where this section and the one above differ, this one holds. The second reading named one heavy line, three middle
ones, two half-mended ones and three light ones; each mend below has a door that is red without it (run once with
the mends taken out: exactly the six new doors of the first commit failed).

- "NEVER STARTED" IS THE SERVING MACHINE'S WORD ALONE. The placing side, which has no word of the machine, writes a
  placement that no attempt row answers after the window as UNCONFIRMED (`launch_not_asked`), never as ended; the
  order waits, and a cancel or the Owner's write-off is its way out. Only the serving machine's own look-up "I do
  not hold this key" ends it `gpu.start_window_passed`, and a key its scope holds after all runs on as the one
  launch. Old rule carried: the close "start window passed" came only after the node's own status "absent" on a
  dispatch its journal never took (`X/issuer/connector/sends.rs`). Doors:
  `gate::a_workload_its_machine_launched_while_cut_off_for_longer_than_the_start_window_runs_on_as_one_launch_and_its_order_is_not_placed_again`
  (a pin with `retry_safe: false`), `gate::nothing_is_placed_on_a_machine_whose_offer_is_older_...`.
- `gpu.offer.stale_after_ms` IS RISKY (seven risky keys): it decides what is placed, what is written unconfirmed and
  what a machine still starts. A value under two cadences of the serving loop (`gpu.loop.serve.every`) is read as
  two cadences, because the old key counted steps and meant two; no other floor. Door:
  `gate::a_window_of_zero_is_read_as_two_cadences_so_an_order_is_still_placed_and_launched_and_a_members_change_of_the_key_is_refused`.
- AN OWED OUTPUT HAS A BOUND. WHEN THE OLD ORDER CLOSED: on the node's signed receipt of the end; the return of the
  outputs was a record apart from the job (`JOB_RETURN` of `X/issuer/returns.rs`), followed at each housekeeping
  pass; a fetch that did not arrive was asked again, and an output the node would not serve was recorded as refused
  and never asked again. So an output never held an old order open. Here the attempt's end still waits for its
  outputs (the scope must not be told to forget a payload that is not home), and the wait now ends four ways: the
  bytes come home; the scope refuses the fetch with `gpu.output_gone` (its payload is gone for good: the output's row
  says so, and that is final; any other refusal proves nothing and the output stays owed); a recorded cancel (the end
  the scope told is written though an output is owed, and the order closes as cancelled); the Owner's write-off, for
  an attempt that ended at its scope and whose output is owed for `gpu.write_off.wait_ms` (the row keeps
  `output_owed_since`; the end keeps what the scope measured, with the cause `gpu.written_off`). (An output above
  256 MiB stayed owed until the eighth run, which brings it home in stretches.) Doors:
  `gate::a_cancel_of_an_order_whose_output_is_owed_ends_the_attempt_and_closes_the_order_and_the_scope_may_then_forget`,
  `gate::an_output_whose_payload_is_gone_for_good_ends_the_wait_with_its_word_and_an_output_owed_past_the_wait_is_written_off_by_the_owner`.
- A LOOK-UP THAT ERRS HAS A BOUND. After it has erred for longer than the window the attempt is unconfirmed, with
  the moment, so that it can be written off; the placing side does the same for an open attempt whose machine's
  offer is old. A scope that answers again takes the attempt back to the state it tells. Doors:
  `gate::a_look_up_that_errs_for_longer_than_the_window_leaves_the_attempt_unconfirmed_and_the_owner_can_then_write_it_off`,
  `gate::an_open_attempt_on_a_machine_whose_offer_is_old_is_written_unconfirmed_by_the_placing_side_and_runs_on_when_its_machine_is_back`.
- THE PLACING LOOP LETS A BOX GO (money: a box nobody lets go costs until someone looks). The loop that looks boxes
  up asks the provider ONCE to take a box down when the one rule of `gpu.box.let_go` allows it: its attempt ended
  and its outputs are home, or the kept time has passed; its attempt never was; the end it was asked with has
  passed. The request goes through the port, judged where the box's row lies. A let-go whose fill is held for an
  ask does not stop the pass (it places the orders of the whole vault): the box is written letting go, the held
  request stands with the act that ends done, and the loop does not ask a second time; no door proves the held
  case, because the stand-in provider's entry does not ask. Door:
  `money::a_box_past_the_end_it_was_asked_with_is_let_go_by_the_placing_loop_with_one_request_and_a_box_in_use_is_not`.
- THE FRAME OF A RENT CARRIES THE PROVIDER'S QUOTE, never an order's ceiling. `gpu.box.quote` (a read) answers the
  quote before the frame is made; `gpu.box.rent` refuses a frame that carries more (`gpu.amount_not_the_quote`) or
  less (`gpu.quote_short`), and the hold is given back. Door:
  `money::the_frame_of_a_rent_carries_the_providers_quote_and_a_frame_that_carries_more_is_refused_and_spends_nothing`.
  What a box cost in the end (a hold settled at less than its amount) is still G21.
- An attempt that is stopping stays stopping while its scope still says running; the stop is asked again at each
  pass and counted once (a unit test of `settled`).
- THE DECLARATION IS TRUE. A launch and a stop are made inside the serving loop's own act, and the let-go of a box
  inside the placing loop's, until the core judges a nested call of the pack's own verb as the pack's own work
  (need GPU-N1). `gpu.attempt.launch` and `gpu.attempt.stop`, which no code path served and no door proved, are
  OUT of the declaration until then (their code is in the patch kept with the run's hand-in). `gpu.box.rent` and
  `gpu.box.let_go` stay: a person calls them, and doors prove them.
- OUT of the declaration: the four keys that changed nothing (`gpu.rent.overflow_after_ms`,
  `gpu.machine.drain_clear_by`, `gpu.session.renew_lead_ms`, `gpu.decide.asks_per_hour`). OUT of the tree, called by
  no body: `selection` (the old `X/selection.rs`: the next piece that needs it is a decider's rank slot),
  `billing` (the old `X/issuer/billing.rs`: needed when a box's bill is settled, G21), `step::overrun_ms` and
  `step::renew_due` (the old `J/step.rs`: the renewal of a long session), the decider's ask window (the old
  `K/decider.rs`, `SlotAskWindow`: it needs a row to count in). The old file is the source when each is needed.

- A CALLER'S KEY ON `gpu.order.place` (asked by the pack that trains models, which places orders here). An order's
  id was made from the placing act alone, so a caller that tried again under a fresh act placed a second order. Now
  a key may follow the form's bytes (the key as bytes with their length; a frame with no key reads as before):
  with it the order's id is a fingerprint of the place, of the one the act is for, and of the key, never of the key
  alone; the key is stored nowhere; a place that finds the order standing writes nothing and answers it as it is
  now. The key's ceiling is 256 bytes, a constant in `body/orders.rs` (a bound on what a frame makes the body hash,
  no policy; the pack had no key for it). An order the act is not shown cannot be seen by the body: the write's own
  check (the order's key is absent) is what keeps a new order from being placed over it. `gpu.order.place` holds no
  money, so there is no hold to count twice. Door:
  `gate::the_same_callers_key_under_two_acts_places_one_order_another_member_with_that_key_gets_an_order_of_their_own_and_a_cancel_finds_it`.

NOT DONE in this run:

- SENTENCE 3's door still reopens after the attempt row is committed, and its name now says so: the test set-up has
  no way to close a vault between a fill of a port and the commit of the act that called it.
- `AttemptRow` gained three fields with `#[serde(default)]` and no `skip_serializing_if`: the row is also answered
  inside `OrderSeen` in a positional form, where a skipped field cannot be read back.
- Not checked: two machines (a second writer of one attempt row); the nested-call patch against today's core.

## What the pack is

Which machine runs a work order, and when. `src/lib.rs` holds every name. `src/forms.rs`: the rows, the verbs' forms
and the forms of the three ports. `src/declaration.rs`: thirteen kinds, sixteen verbs (two of them the loops), the
Setting keys (seven risky), three ports. `src/body/`: `orders.rs` (pin, withdraw, place, cancel, the reads, the
drain's clear), `placing.rs` (the placing loop), `serving.rs` (the serving loop with its launch and its stop, the
write-off), `renting.rs` (the quote, the rent and the let-go of a box).

- An order is one row written once, with six kinds of row beside it whose keys begin with the order's stored id
  and `/`: an erase of the order takes them all, with the large bytes of its outputs.
- The placing loop (the home machine) reads the open orders, the offers and the attempts, and writes each order's
  state and its next placement. Attempt n + 1 is not placed while attempt n is open; an attempt whose end is not
  known blocks its order until the Owner writes it off.
- The serving loop writes this machine's offer, launches the placements that name the machine through the pack that
  fills `gpu.scope`, looks up what runs, stops what was cancelled, brings home the outputs of what ended (length and
  hash checked before a row is written) and then tells the scope that it may clean the payload.
- Every loop still acts in its OWN act: a job declared at the vault's level is judged for the whole vault and may
  write a row where its order lies. The brief's nested call of each launch and stop waits for need GPU-N1 (see the
  mend run above).
- A verb called by hand reads every row cut to the place of the call: an order out of reach answers
  `gpu.no_such_order`, as one that is not there. A workload's id is its pin's digest AT THE PLACE of the pin, so a
  pin never reaches a row of another place.

## The ports, and the choices made for them (each one line for the lead)

Every operation of the three ports answers inside the vault (`Reach::Inside`): ONE pack fills it for one call, and
this pack names that pack: `gpu.scope` by the Setting `gpu.scope.filled_by` (a machine's), `gpu.decide` by
`gpu.decide.filled_by`, `gpu.rent` by the part before the `/` of an entry of `gpu.rent.accounts`
(`<provider pack>/<account id in hex>` to the lines that may pay under it). The two `filled_by` keys are not in the
brief's list of Settings; both are NORMAL.

- `gpu.scope`: describe, launch, stop, look_up, output, signal, forget. A launch's ask has no field for a secret. One key
  starts at most once. The machine's id is what the filler answers to `describe`: the core hands a pack no machine
  id (the context names none), so it is data of the filler and not proof by the Gate.
- `gpu.rent`: quote, up, down, look_up. The quote carries the order's typed request; with no class or region named
  the provider picks what meets it and says in its terms which it quoted. The placing loop looks up every box that
  is neither gone nor lost: a box that is up is written up with its resource, a box taken away is lost.
- `gpu.decide`: choose. Asked at the rank, the place and the after slot ("A decider at three slots" below).
- The brief's two entries `gpu.attempt.settle` and `gpu.box.settle` are not declared: with operations inside the
  vault no outcome entry is called; the answer of a port call is read in the act that made it.

## The gate, sentence by sentence (the brief's section 6)

"Door" names the test of `tests/gpu_jobs/`. Every door named below passes on the branch as committed. A sentence is
PASSED only where the door proves all of it on the core as it stands; where a part needs something the core lacks,
the sentence is NOT PASSED with the need's id, and the door proves what the last column says.

| # | Sentence | Result | Door, and what it proves |
| --- | --- | --- | --- |
| 1 | at home with no money: pinned, placed, launched through the scope the host fills, ended, done; no row of Line changed | NOT PASSED on a real machine: its run there is still owed (G1, gpu-19); the context names no machine | `gate::with_a_pack_filling_the_scope_an_order_is_pinned_placed_launched_ended_and_done_with_no_step_by_hand_and_no_row_of_line_changed` : the whole path against a pack that fills the scope; the output comes home byte for byte; one launch; no row of Line changed. Through the base host's own filler, with stand-ins for the card's tool and for the service manager, `hosts/home/tests/train_order_on_a_card.rs`: an order whose request names a card runs in a unit given that card, one that names none in a unit given none |
| 2 | placing twice under one act id is one order; a workload is written once; a workload that opens a network is refused on `place` and asks as a send on `place_open` | PASSED | `gate::placing_twice_under_one_act_id_is_one_order_and_a_workload_is_written_once`, `gate::a_workload_that_opens_a_network_is_refused_on_place_and_asks_as_a_send_on_place_open`  |
| 3 | closed after the launch's intent is committed; after a reopen and a tick the act is looked up by its id, the scope saw one launch, the journal has one "started" | NOT PASSED: G1 (gpu-19); G4 (a launch is not a try of the core's work here: a try cannot wait on a held act yet, so there is no journal entry "started") | `gate::after_a_close_and_a_reopen_once_the_attempt_row_is_committed_and_a_tick_the_scope_saw_one_launch_and_the_order_has_one_attempt` : the vault is closed AFTER the attempt row is committed (the test set-up cannot close it between the scope's launch and that commit), reopened, ticked; the filler saw one launch; one attempt |
| 4 | attempt two is not placed while attempt one is open; an attempt whose end is not known stays `gpu.attempt_unconfirmed` and is not launched again | NOT PASSED for a real machine: G1 (gpu-19) | `gate::attempt_two_is_not_placed_while_attempt_one_is_open`, `gate::an_attempt_whose_end_is_not_known_stays_unconfirmed_and_is_not_launched_again` , against the filler pack |
| 5 | a member of another project reads no order outside the call's place; a guest reads an order and can place none | PASSED | `gate::a_member_of_another_project_reads_no_order_outside_the_calls_place`, `gate::a_guest_reads_an_order_and_can_place_none`  |
| 6 | an erase of an order removes its rows of `gpu.open`, `gpu.cancel`, `gpu.order_state`, `gpu.placement`, `gpu.attempt` and `gpu.output` | PASSED | `gate::an_erase_of_an_order_removes_its_rows_of_open_cancel_state_placement_attempt_and_output` : with the pack switched off; each kind is asserted to be there before the erase; a scan of every stored row |
| 7 | money leaving: a cash line at zero rents nothing and no intent exists; with `gpu.rent.accounts` empty no account is used; after the cap is raised the hold is committed before the intent and stays held while the create's outcome is not known; a provider that cannot end a box itself is not asked | NOT PASSED: G21 (gpu-6) and G103 (gpu-7): the Gate settles the hold in the act's own commit, so "stays held while the outcome is not known" cannot hold | `money::with_the_rent_accounts_empty_no_account_is_used_and_the_line_counts_nothing`, `money::a_provider_that_cannot_end_a_box_by_itself_is_not_asked_for_one`, `money::a_line_whose_cap_is_zero_rents_nothing_and_after_the_cap_is_raised_the_amount_is_counted_and_one_box_is_asked_with_an_end`, `money::the_frame_of_a_rent_carries_the_providers_quote_and_a_frame_that_carries_more_is_refused_and_spends_nothing` : a real line of the vault; the hold is given back on each refusal; the amount held and spent is the provider's quote |
| 8 | data with no copy: a box is not let go before its outputs are held by another machine or the kept time has passed | NOT PASSED: the context names no machine (a body cannot tell which machine holds a row's bytes) | `money::a_box_is_let_go_once_the_outputs_of_its_attempt_are_held_in_the_vault`, `money::a_box_whose_output_did_not_come_home_is_kept_until_the_kept_time_has_passed` : "held" is read as held in the vault on the machine that asks; while neither holds, the provider is not asked to take the box down; `money::a_box_past_the_end_it_was_asked_with_is_let_go_by_the_placing_loop_with_one_request_and_a_box_in_use_is_not` : the loop lets a box go by the same rule; `money::a_let_go_that_comes_before_the_word_on_the_create_is_owed_and_nothing_is_sent_and_the_word_sent_releases_it_with_one_down`, `money::the_word_not_sent_ends_the_box_and_no_request_to_take_it_down_is_sent`, `money::a_second_word_for_a_box_already_told_changes_nothing`, `money::a_box_whose_create_is_never_told_is_written_off_by_the_owner_only_after_the_wait_and_a_late_word_sent_still_takes_it_down` : no box is let go at its provider before the word on its create; told not sent, nothing is asked; a word that never comes is said in the state and ended by the Owner's write-off alone; `money::a_create_told_not_confirmed_is_not_written_gone_and_a_look_up_that_finds_the_box_makes_it_up_and_an_owed_let_go_goes_out_once`, `money::a_create_told_not_confirmed_whose_provider_shows_no_box_stays_for_the_owners_write_off_after_the_wait` : a create told not confirmed is looked up, never written gone |
| 9 | a secret leaving: a launch's ask has no field for a secret; a machine whose `gpu.machine.execution` is `off` launches nothing, and a member's change of that key is refused | NOT PASSED for one machine: G210 (gpu-15), the door sets the key at the vault; G1 (gpu-19) | `tests::the_ask_of_a_launch_names_every_field_and_none_is_a_secret_which_this_test_proves_by_compiling`; `gate::a_machine_whose_execution_is_off_launches_nothing_and_a_members_change_of_that_key_is_refused`: the reason names the Setting; a member who may set the vault's Settings has her change of a normal key admitted and her change of this key refused for its risky mark |

Eight more doors, of rules the brief and the old tests keep, all passing: `gate::a_cancel_of_an_order_whose_attempt_runs_waits_for_that_attempts_end_and_the_attempt_is_stopped_at_the_scope`,
`gate::the_owner_writes_off_an_unconfirmed_attempt_only_after_the_wait_and_its_order_then_starts_nothing_more`,
`gate::an_output_whose_bytes_do_not_match_what_the_machine_stated_is_recorded_as_refused_and_holds_no_bytes`,
`gate::a_withdrawn_workload_takes_no_new_order_until_it_is_pinned_again_and_an_order_names_a_wait_after_now`,
`gate::an_order_that_comes_after_another_waits_until_that_one_is_done`,
`gate::a_running_attempt_with_a_cutoff_is_signalled_at_50_80_and_95_percent_warned_and_stopped_at_its_maximum`,
`money::a_box_that_was_asked_for_is_written_up_when_the_provider_says_so_and_lost_when_the_provider_takes_it_away`,
`gate::a_drained_machine_starts_nothing_a_stale_offer_costs_an_attempt_of_zero_seconds_and_the_owners_clear_lets_the_order_run`
(the brief's kept rule "a stale fact costs an attempt of zero seconds, not a wrong start", and the drain's clear)
. Four more of the fifth run, for the callers of the pack and the filler of its port:
`money::a_box_a_sweep_shows_that_no_row_knows_is_shown_to_the_owner_and_only_his_verb_takes_it_down_once_and_a_box_a_row_knows_is_left_alone`,
`gate::by_the_callers_key_the_standing_order_is_read_and_another_member_with_the_same_key_reads_nothing`,
`money::a_cancel_by_the_callers_key_with_none_standing_places_nothing_and_of_a_standing_order_ends_it_as_a_cancel_by_id`,
`gate::the_named_read_answers_one_outputs_stretch_with_its_row_alone_and_refuses_a_stretch_past_its_end`. Three more of the sixth run, of the sweep's report:
`money::a_box_written_off_on_a_doubt_that_a_report_then_shows_reads_its_create_as_sent_and_its_owed_let_go_goes_out_once`,
`money::an_unknown_box_still_shown_after_its_let_go_is_asked_for_again_by_the_owners_verb_and_the_state_says_since_when`,
`money::a_report_with_a_label_of_another_form_is_refused_whole_and_no_row_changes`. Three more of the seventh run, of a box that is letting go and that its provider still has:
`money::a_box_whose_delete_the_provider_refused_and_still_shows_up_is_asked_to_go_again_after_the_wait_and_not_before_and_gone_settles_it`,
`money::a_look_up_that_says_the_last_delete_failed_and_a_persons_own_let_go_each_ask_a_box_that_is_letting_go_again_at_once`,
`money::a_box_that_is_letting_go_and_that_its_provider_stopped_with_its_disk_kept_is_not_written_lost_and_is_asked_to_go_again_after_the_wait`.
Three more of the eighth run: `gate::an_output_above_256_mib_comes_home_whole_in_stretches_and_a_read_across_two_of_them_answers_its_bytes`,
`money::the_loops_look_up_names_the_boxs_place_so_a_provider_that_answers_only_where_its_account_stands_is_reached_and_the_box_is_settled`,
`money::a_down_held_for_an_ask_stands_as_one_ask_for_its_box_through_four_passes_of_its_marks_wait_and_the_owners_yes_sends_it_once`
(named so since the eleventh run, which lets the mark stand for one wait only).
The table's results are unchanged by the eighth run.

The four every pack owes: installed and used with no step by hand (door 1); close, reopen and tick with the same
result once (door 3); a second reader who must not see does not see, tried in another place with the power and in
the order's place without it (door 5); an erase reaches everything with the body switched off (door 6).

## The needs of the core (none filed: the brief lists each by its id)

| Need | What it blocks here |
| --- | --- |
| G1 (gpu-19): the base host's filler of `gpu.scope`. It is built (`hosts/node/src/outside/local_scope.rs`), and offers the cards of its machine and gives a unit the one card its attempt was placed on ("A card" below). What is still owed is a run on a real machine | sentence 1, until `hosts/home/tests/train_order_on_a_card.sh` has run on a house machine with a card; sentences 3, 4 and 9 have no such run planned |
| the context names no machine (the trial's CR-code-1) | sentences 1 and 8; the machine's id comes from the scope's filler |
| G4 (gpu-1, gpu-2): a try cannot ask, send or wait on a held act yet | sentence 3's journal entry; an attempt is not a try of the core's work |
| G21 (gpu-6), G103 (gpu-7) | sentence 7: what a box cost, and a paid request on the hold of its work; the bill of a box is not settled by this pack; the amount of a rent whose create was told not sent is not given back |
| G210 (gpu-15) | sentence 9: `off` at the vault and `on` for one machine |
| GPU-N3 (filed by the tenth run; the core's open line CHAN-R9): an envelope of more than one row | no sentence; a launch names the workload's row and leaves the order's and the placement's unnamed |

## Old lines, and what stands for them

Old paths are in the old repository; `K/` is `crates/oneiron/src/work_order/`, `Q/` `crates/oneiron/src/job_workload/`,
`J/` `crates/oneiron/src/gpu_job/`, `X/` `crates/oneiron-server/src/gpu_execution_node/`.

| Piece | Old lines | Here | State |
| --- | --- | --- | --- |
| Whether an order fits a machine: `K/fit.rs`, `K/blocker.rs`, `Q/device.rs`, `Q/scope_bounds.rs` | 1,471 | `src/fit.rs`, `blocker.rs`, `device.rs`, `scope_bounds.rs` (merged) | done; see "Not built" for a device's sharing |
| Who starts first, and where: `K/rank.rs`, `K/place.rs`, `X/selection.rs` | 410 | `src/rank.rs`, `place.rs` (merged) | done; `selection` was called by no body and is out of the tree (the old file is its source) |
| The loop over the orders: `K/pass.rs`, `K/start_check.rs` | 1,102 | `src/body/placing.rs` (182) and the launch of `serving.rs` | done |
| What follows an attempt's end: `K/after.rs`, `K/setting_keys.rs` | 263 | `src/after.rs` (merged) | done |
| A decider for a slot: `K/decider.rs`, `K/decider/setting_keys.rs` | 820 | `src/decider.rs` (merged); the call in `placing.rs` | the reading done; the body's part of it: see "Not built" |
| The pinned workload: `Q/pin.rs`, `Q/pin_shape.rs`, `Q/record.rs` | 523 | `src/pin.rs` (merged); the row in `orders.rs` | done |
| The quote, the end and the write-off: `J/offer.rs`, `J/step.rs`, `J/write_off.rs`, `X/issuer/billing.rs` | 887 | `src/quote.rs`, `step.rs`, `write_off.rs` (merged); the write-off's door in `serving.rs` | done; the bill was called by no body and is out of the tree until G21 |
| The declaration, the kinds, the state tables (rewrite): eleven files of `K/` and `Q/` | 2,805 | `src/lib.rs`, `forms.rs`, `declaration.rs`, `body/orders.rs` (1,473) | done |
| An attempt as a try (rewrite): seven files of `J/`, the old dispatch folder, the old host file | 3,513 | `src/body/serving.rs` (290), `renting.rs` (81) | part: see "Not built" |
| Outputs that come home (rewrite): `J/result_landing.rs`, `X/issuer/returns.rs` | 416 | in `src/body/serving.rs` and `orders.rs` | done; what becomes of an output (`output_to`) is the asking pack's |

The rules of `K/pass.rs` that the loops keep: the ends of open attempts are read first, so an order whose attempt
ended may run again in the same pass; later orders of a pass fit against the room its earlier placements took; a
launch refused for a busy device is an attempt that never started, any other refusal is the cause as it is; a
machine an order is limited to that offers nothing is not read as idle; a machine whose own switch is not `on` when
it takes a placement ends that attempt at zero seconds; an order's wait that ran out gives it up
only before its first attempt; a placement, an attempt, an order and a cancel are each written under what their act
read; a cancel of an order whose attempt is open is recorded and waits for that attempt's end, and the order then
closes as cancelled and is never placed again. The rules of the write-off door (`J/write_off.rs`): only an unconfirmed attempt; a scope that can still tell
refuses it; one write ends the attempt and closes the order (cancelled when a cancel was asked); the key never
starts again. The pin is checked again before a machine takes it (it is still the pin its digest names, and its
shape holds), and an order that waits until a moment names one after now. The rules of the returns (`X/issuer/returns.rs`): length and hash are checked before a row is
written; an output that does not match, or that the scope refuses for good (`gpu.output_gone`), is recorded as refused
and never asked for again; a fetch that did not answer is asked again; the machine is told it may clean once
nothing is owed.

## What stays after an erase, and why

An erase of an order takes the order and its rows of the six kinds, with the bytes of its outputs. What stays:
- `gpu.workload`: a pin belongs to no one order. It holds the scope's own text of what runs and its arguments,
  which is content: it goes by the erase of its own row (the Owner erases the workload). No row of an order
  repeats a word of it.
- `gpu.offer`: a machine's facts, no content; made again at every pass.
- `gpu.box`: ids, a state, a rate and moments, no content; it stays so that a box that still bills is not forgotten.
  The erase of a box's own row takes the mark of its held request to take it down (`gpu.box_down`: a moment).
- `gpu.unknown_box`: ids, the provider's own name of a box and its status word, no content of the vault; it stays
  so that a box that may bill is not forgotten.
- A write's answer the Gate keeps: ids, states and counts only. An output's bytes are answered by a read.

## Not built, and why

- The offers an order may land on for a hooking pack, a request to take a box down that names the box's row, and an
  output fetched over several passes: each is said in "The eighth run" above, with what a next run builds.
- A device's sharing: the form of a machine's device has no field for how its holder shares it, for how many may
  claim it, for a device that is withheld, or for memory it shares with the host. How a holder shares it is read from
  the pack's own placements ("The line and the shared card" below); a device held by a run they do not name is read as
  held alone. The old serving side's rule by the device's count is not kept: the memory each states says who fits.
- A machine's free disk is a number, not an absent fact: a machine that does not measure its disk and says 0 blocks
  every request that asks for disk.
- The fit gives no reason about a machine's work role: the old fit has none, and the place rule ranks by role.
- What the ported modules could not keep behind the first signatures, and what became of it. Kept as the old code
  has it, against the first signatures' doc lines: a request may name no thread and may claim one kind twice; an
  output's name is a relative path; a late step gives the highest checkpoint alone and the stop at every step at
  or past the maximum; a quote adds the rounding step whole; a bill with no measure of the machine is zero.
  Not kept, for want of a field: the old pin's template digest, commit and contract (they are inside the scope's
  own text of what runs now, which this pack does not read: the pack that fills `gpu.scope` checks them); a
  quote's digest and the refusal of a price shape; the boot clock in a bill's bracket.
- Of the old decider, the body has: asked only with two or more options, never for the machine of an order whose
  limits name one, a miss said in the kept rule's reason, the wait as a reason until
  `gpu.decide.place_wait_reask_ms`. It has NOT: the count of asks per
  hour (it needs a row, and the brief's ten kinds hold none; its key and its window are out of the pack until then), one deadline shared by a pass, the in-time check of
  an answer (a filler answers while the body runs: no clock is read in between).
- A signal that the scope's filler refuses is not sent again (the old code sent the warning until it was taken).
- The placing loop PROPOSES a box and rents none ("A home or a box" below). The rent and the let-go are verbs a
  person (or a pack) calls. The key `gpu.session.renew_lead_ms` is not declared until a body reads it: the renewal
  of a long session (the old pull request 10521) is not built.
- A box's bill is not settled here (G21).
- The signals of a running attempt (`step::due`) are sent by the serving loop for every attempt with a cutoff,
  rented or not, through the operation `gpu.scope.signal`. "Since the last pass" is read from the moment of the
  machine's last offer, so a pass whose write is refused sends its signals again: a signal is safe to repeat.
- A later step is not judged again for the one who placed the order (G12, which the brief lists as one that can
  wait): the loops act under the pack's own Grant, and an order whose placer lost their Grant is still placed.
- A key a machine runs that no placement knows is stopped, and not shown anywhere: a pass's report has no field
  for it.
- A drain is cleared by the Owner's verb alone; the old key for who may clear it is not declared.
- `gpu.caps` is read as a count of open attempts by the cap's name; the old code's other measures are not carried.
- Staging rows of the vault into a workload's inputs: left out by the brief's choice (`CHOICE[staging]`).
- The three designs the brief's last section names as proposed and not ruled are not built. The room the second
  one asks for is kept: a request names tools with their versions (`Request.tools`), a machine's offer lists the
  tools it has (`ScopeFacts.tools`), and outputs are declared, hash-checked and kept with `output_to`. For the
  third: a request with threads and memory and no device is an ordinary order; nothing in the forms or the body
  assumes a device.
- Two machines: an offer, a placement and an attempt are each written on one machine, and the loops were proved on
  one. No door uses a second machine.

## Marks

`CHOICE[GQ-1]` (a cutoff is needed only where money can leave), `CHOICE[GQ-3]` (a box goes with its job),
`CHOICE[GQ-4]` (the disk is kept inside the quote), `CHOICE[GQ-5]` (the name stays `gpu`, behind the constants of
`src/lib.rs`). GQ-2 is not in the first build.

## The names other packs lean on

`gpu.order.place`, `gpu.order.cancel`, `gpu.order.read`, `gpu.order.by_key`, `gpu.output.read` with their forms; the kinds `gpu.order`, `gpu.order_state`,
`gpu.attempt`, `gpu.offer`, `gpu.output`; the ports `gpu.scope`, `gpu.rent`, `gpu.decide` with the forms of every
operation; the seven risky keys; the key `gpu.rent.down_again_after_ms` and the port's word `gpu.rent_delete_failed`. All are in `src/lib.rs`, `src/forms.rs` and `src/forms/rent.rs`, and written out field by field in the
names page of this build.

## The stand-ins of the tests

No outside service: nothing of this pack leaves the vault. The two filler packs of `tests/gpu_jobs/` answer in the
forms of the ports. `scope_filler` is a scope with one machine and one device that keeps what it was asked in rows
of its own; a test ends a workload, makes the scope lose a key, refuse its look-ups or its outputs, or lose a
payload for good, with a verb of that pack (the machine's side).
`rent_filler` is a provider with one price that answers a start with "asked" (the box is not up yet) and counts
what it was asked. No real provider's shapes are claimed: a provider pack's own wire is that pack's.

## A home or a box (row seat-rent-only-after-home-and-a-booking)

An order a lead authorised (H2) that names `rent_from` has ONE next attempt, for which a home and one rented box
compete. Any other order is as it was: its rent is a person's call, by the ordinary forms, for the ordinary quote.

- WHO HAS THE ATTEMPT is one row, `gpu.claim` (order, attempt). The home branch (`placing::write_starts`) and the
  rent (`renting::claim::rent`) both write it as they read it, so one of the two commits. The states: `Waiting`
  (every home that could run the order is only busy, since `busy_since`), `Proposed` (that lasted
  `gpu.rent.overflow_after_secs`, 600 by default), `CapReached`, `Home`, `Rented`. The first three are nobody's: a
  proposal costs nothing and a home that is free first takes the attempt. A claim that is nobody's goes when its wait
  or its order is over. Its round never does: the row then holds the last one alone (`ClaimOver`), which reads as no
  claim, and the next claim on the attempt starts under a later round.
- THE WAIT counts only while the order could run: only device, memory or threads that others hold. A home that is
  off, gone, drained or of another pin, a cap, a hold, a retry's wait, a deadline the run no longer fits before, a
  task that no longer stands as it was dispatched: each takes the claim away, all but its round, and the wait starts
  again from nothing.
  An order limited to named machines or devices is never rented for.
- WHAT A LEAD BOUND beside his ticket (`fleet/window.rs`) holds for a box as for a home. An end sooner than the ticket's
  deadline ends the wait, and the box is asked for by it. The daily hours keep the order from both: the wait starts at
  their opening. An order bound to a storage is never rented for, since a box that is not made yet shows none.
- AN ACCOUNT IN COOLDOWN (`fleet/boxes.rs`) rents no box by a claim either: it is neither quoted nor rented before the
  cooldown's moment, by the one rule of both ways to rent (`renting::not_held_off`). The proposal stands meanwhile, and
  a home that is free takes the attempt.
- THE PRICE is one amount for everything the box may bill until its disk is let go (`forms/all_in.rs`, the codec of
  the managed providers: the header `all-in`, version 1, then the form). It is no rate by the second. `gpu.box.quote`
  answers the ordinary `BoxQuote` with the exact offer after it; `gpu.box.rent` takes `RentArgs` with that offer after
  it. A call for a bound order without the offer is refused, and a managed provider reads no ordinary frame.
- THE MONEY is reserved by the line's issuer before the call (`host_node::rental::admit`). The body asks the core
  what stands under the paid effect (`gate.internal.effect_money`, an internal read of this pack alone) and refuses
  unless it is this very act's reservation: this line, amount, unit, lead, provider and account. The effect's id is
  made of the attempt, the round and the operation; it is not the launch's key. A failed draw writes `CapReached`
  with its account, and the order says `gpu.rented_cap_reached`. No other account is tried; after another whole wait
  it is a new round.
  A reservation nothing was sent under (a home took the attempt during a question or after a create that failed, the
  offer changed, the proposal was taken back or went with its wait or its order, the create was stopped before it
  left) goes back when the issuer's side is asked again, never by time. Whatever it answers then, it first gives back
  every round no box is proposed under, at the account it is asked about. The meter's record names no order: without
  its round a reservation is never found again, and under a round that came back the kept answer to a refused create
  would pass for a box. So rounds only go up. A home that takes the attempt from anyone ends the round it finds, so
  what that round reserved is an earlier one's. A held act whose reservation went back ends refused at its yes.
- THE CREATE is bound to the claim. The provider's fill commits its request before this act commits the claim, so the
  core lets a paid request that names a bound row leave only after the paying act ended done, and only while the row
  is as that act wrote it. An order stopped in between writes `stopped` into the claim, and nothing leaves.
  Nor does it leave, or a held rent go on, once a newer revision of a signed limit it was reserved under stands.
- THE BOX is `Asked` until its provider says more, with the end it was offered with, also after a yes that came late.
  A box whose create cannot be confirmed keeps the attempt and the money: no home takes it, past any window. The
  attempt comes back only when the core says that the create did not leave or did not take, or when a box that was made
  is over and nothing was ever placed on it.
- A PLACEMENT on it is written when the provider shows it up under its key AND the machine it names offers itself
  (`OfferRow.rented`), with `box_id`, `hold` and the attempt's own key. No other order runs there: it is told
  `gpu.not_this_machine` of it, and `gpu.machine.pick` says the same.
- LETTING IT GO: every output its run declares is held in the vault, or it never had a run and its order is closed.
  Time that passed lets it go only when its card is unused or nobody reaches it ("A rented card for a project").
  A sweep's report never makes such a box known: what does not match its row is set apart as an unknown box.
- NOT HERE: who calls `admit` (no loop does yet), and an extension of a box (its end is never moved).

## An approved order by its name (Thu 24 Dec 2026)

A lead that acts by programs gives an order by the name the operator approved it under.

- WHO SAYS IT IS APPROVED is the port `gpu.approved`, which the host fills and no pack can. The base host answers with
  what the lead's clock wrote last (`native_job::approve_orders`), read again at every ask, a held order's yes included.
  Where no host fills it, no order is approved.
- `gpu.order.authorize` stays a person's own direct act: a program that calls it is refused. `gpu.order.submit` stands
  under the same power and brings a name and a note, never a word of an order: ticket, assignment, workload, budget and
  end are the port's.
- THE TICKET is made in the act, on the plan that the offers standing now give those words (`detached::planned`), and
  is judged by every rule of a ticket its lead brings. That one's plan is checked by the same function: it is made once
  more and is that very one.
- ONCE is the ticket's id, which the operator chose. `gpu.order.submit` given again answers what stands and writes
  nothing; where the ticket's id holds another order than the approved one, it is a conflict.
- `gpu.order.approved` with nothing standing tries every rule but the request note's: an order that would be refused
  leaves no note behind.

## A card (Thu 24 Dec 2026): how a request names one, and what an attempt ran on

- THE OFFER lists each card of the machine by the id its driver's tool gives it, under the kind `gpu`, with its memory
  and with two features: that id and the card's name, each written as one word of small letters. A claim whose
  `features` hold the id names that one card; an order's `limits.devices` names it by the id as it stands.
- THE UNIT gets the card its attempt was placed on and no other; one placed on none sees none. The base host's scope
  gives an attempt one card at most. `hosts/job-unit/README.md` says which nodes that is and what the fence does not
  hold.
- WHAT IT RAN ON is a row of its own beside the attempt, `gpu.attempt_ran_on`: the card's id and name, and the versions
  of its driver, of the kernel and of each tool the request names, as the scope read them when it started the unit.
  The scope tells it at the look-up (`ScopeLookedUp`, whose bytes without it are those of `ScopeSeen`), it is written
  once, and `gpu.output.read` with no name answers it for the attempt asked for. What was not read is `NotRead`.
- NOT SEEN YET: a real card. Every test has stand-ins for the card's tool and for the service manager. The run on a
  machine with a card is `hosts/home/tests/train_order_on_a_card.sh`, and it is owed.

## The line and the shared card (Thu 24 Dec 2026): who is served next, and who runs beside whom

- THE RULE is one Setting, `gpu.rank.rule`, of two words. `first_come` is the ported rule as it was,
  `class_then_fewest_running_then_oldest@1`. `by_share`, the default, sorts what that rule gives by lane: first the
  orders whose project is no lane (they draw on no allowance; the lead decided that they go first), then the lane that
  has used the smallest part of its allowance. A class counts inside a lane, never across two. Inside a lane the ported
  rule stands: the lane economy divides an allowance among families, and an order names none.
- WHAT A LANE USED is asked of the lane economy's port, `lane.share_used`; no power of that pack is asked for. The pass
  hands it when this pack's attempts of the orders placed in the project ran, an open one up to now, for the lane economy
  records no use yet. It answers from its own rows how much of that lies in the lane's running period, and what that
  period allows. Nothing is asked for one order that waits, nor where none lies in a project. The attempts are read only
  while a lane stands beside another place in the line; a first question with no runs says which projects are lanes.
- THE PORT IS ASKED FOR EACH PROJECT, beside an order there (`Call::port_beside`), and the request names that order's
  place. The loop's own act is judged there: a job at the vault's level contains no place of a world, and may name only
  one where it was shown a row. A pass that a person calls may name none: it is judged where it was called, and the lane
  economy reads its Settings at the place the request names, which lies inside. An order in a facet of a project draws
  on that project's allowance.
- NO ANSWER, NO SHARE: where the port is refused (`pack.route_halted`: the lane economy is not installed, is off, or has
  another version in force than the program's) or its answer does not read, `first_come` orders the whole line, and the
  read of a waiting order says that rule with the port's word in `why`. One project that got no answer is enough: beside
  the others it would count as no lane and go before them. `talk.room` never falls back so, for it says who may run;
  this port says who is next. Where nothing is asked, the read says `by_share` whether that pack is there or not: the
  order of service is the same, and the pack's own tests hold a pass over orders of no project to asking no port
  (`NoPorts` in `body/placing.rs`, `Alone` in `body/placing/window_tests.rs`).
- TWO ON ONE CARD: an offer names one run for a card and not how that run has it. Both loops read that from the
  placements (`body/cards.rs`). A card that only sharers have, each with its memory stated, is offered to one more that
  fits as a free card with what is left. The serving machine looks again before each launch, as for every other fact.
- AN ALONE ORDER GETS THE CARD: a blocked order holds nothing, but where only sharers keep an alone order out, the
  card they have is kept for it. No later sharer starts beside them, or the card would never be empty.
- WHERE A WAITING ORDER STANDS is a row of its own beside it, `gpu.order_stands`, written by the placing pass when it
  changes and taken away when the order waits no more. `gpu.order.read` answers it after `OrderSeen`, whose bytes stay.
  An order that waits for no card and behind no order (no machine serves, its next try is not due) stands in no line: it
  has no such row, its state says it all, and its answer is `OrderSeen` alone
  (`packs/pack-model-training/tests/train_file_custody.rs` holds it to that).
- AN ORDER OVER ITS STATED DEVICE MEMORY: no rule of the fence covers it. It gives a unit one whole device
  (`hosts/job-unit/src/lib.rs`, `Bounds::device`) and caps the host's memory alone (`src/linux.rs`, `slice_call`).
- THE BASE HOST books a card the same way: whole, or as shared with the memory the job states and the card's own
  (`Resource::SharedDevice`, `check_device` in `hosts/node/src/outside/job_journal.rs`). Its journal is the last to say
  whether one more job starts there. No run of two orders on a real card has been made.

## A rented card for a project (Thu 24 Dec 2026)

What follows is about a box a claim paid for. The tests are `hosts/node/tests/rented_card_for_a_project.rs`.

- WHILE IT RUNS its outputs are read home. The scope of a rented box tells at each look-up what stands of the outputs the
  workload declares (`ScopeLookedUp.so_far`), and the serving loop brings home what changed. Such a row of `gpu.output`
  has the word `gpu.attempt_open`: nobody takes it for an output that is held, and `gpu.output.read` answers its bytes by
  ranges as any other's. The end's bytes take its place. Where they never come, what was read home stays. A home's own
  runs are told as before, since their files are there already. A file that changed is fetched whole.
- UNUSED for `gpu.rent.keep_output_ms`, a card is let go: nothing was placed on it since its provider showed it up, or its
  attempt ended without an output it declares. An order whose box ran nothing waits for a card again. Of the two times a
  Setting gives a box this is the one that lets it go: `gpu.rent.down_again_after_ms` says when a request to take it down
  is made again.
- OUT OF REACH: the attempt is unconfirmed for `gpu.write_off.wait_ms` and its machine offers itself no more. The
  provider's own call takes the box down.
- OVER, by that call or because the provider took it away: an unconfirmed attempt ends as `gpu.lost`, and `gpu.retry` says
  whether the order is tried again. By default it is not.
- THE MONEY of a box that is over is settled by the issuer (`host_node::rental::settle`): what the provider billed, or the
  whole maximum where it says nothing. Until then the whole maximum counts against the limits.
- ONE READ of a project's rents is `host_node::rental::ledger`: each with its offer, its start, its end with who ended it
  and why, what was reserved and spent, and the sum against the signed limits. It tells nobody what `gpu.box.history`,
  `budget.limits.read` and `line.read` do not tell him. Of a box that ran nothing, once another has its attempt, the
  offer's maximum and its times are what stays.
- NOT HERE: who calls `settle` and `ledger`. Like `admit` they are the host's, no loop calls them and no door has them.
  A rent no claim paid for (`gpu.box.rent` in the ordinary form) goes by its line's cap and its Grant's maximum alone:
  the signed limits do not count it before it is made.

## A decider at three slots (Tue 29 Dec 2026): which order goes first, which machine takes it, what follows an end

- WHO IS ASKED is one Setting, `gpu.decide.filled_by`. Where it names nobody, every decision is the rule's and is
  recorded as before. Each option goes with one phrase of facts. A pick that was not offered leaves the rule's.
- RANK is asked in each pass, once for the orders of one class whose lanes have used the same part, where two or more
  wait. The pick goes first, before what steering would weave there; the others keep their order. It is asked whether or
  not one of them can start, and nothing counts the questions of an hour ("Not built, and why").
- A RANK PICK IS TOLD AT ITS OWN PLACE as the line is (`cohort`): the orders of another place are left out of the
  options a placement records, and the decider's words with them. After a miss the line's own reason stands, and the miss
  behind it. An order that waits behind a picked one reads the rule of the line (`gpu.order_stands`), not the pick.
- PLACE offers `wait` beside the machines that fit, even beside a single one, to an order that may wait. Without a
  decider there is no such option: the rule never waits while a machine fits. Looking ahead, a resident run and an order
  for one machine ask nobody and are offered no wait.
- A PICKED WAIT stands as `gpu.retry_not_before`, like a retry's, and names `gpu.decide.place_wait_reask_ms`. It ends with
  the order's own `Until` at the latest. No pass asks for that machine before, and the order proposes no box.
- AFTER leaves `retry_at` open once the rule's tries are used. Picked then, it waits as long as one more try would have.
  No row records the step as a decision.
- THE QUESTION NAMES NO ROW, though its facts are read from rows: orders for RANK, offers for PLACE, the attempt for
  AFTER. One that a filler holds for the Owner's yes is no answer, so the rule's pick stands; but it is bound to no row,
  and no erase of an order takes what was kept of it.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **cash leaves**: A rent is refused when the provider terms it was quoted from are older than gpu.quote.valid_ms allows. Guard: `body::tests::a_rent_quoted_from_stale_terms_is_refused_and_no_box_is_asked`. Break: in `src/body/renting.rs`, `quoted`, `if !left && quote::is_stale(&terms, now, call.setting_int(&keys::QUOTE_VALID_MS, 600_000)) {` becomes `if !left && quote::is_stale(&terms, now, call.setting_int(&keys::QUOTE_VALID_MS, 600_000)) && false {`.
- **cash leaves**: A rent takes its money only from the line the order named. Guard: `tests/gpu_jobs/main.rs::money::a_rent_takes_its_money_only_from_the_line_the_order_named`. Break: in `src/body/renting.rs`, `wanted`, `if order.rent_from != Some(line) {` becomes `if false && order.rent_from != Some(line) {`.
- **cash leaves**: Only one rented box stands for one attempt of an order; a second rent is refused. Guard: `tests/gpu_jobs/main.rs::money::a_second_rent_for_the_same_attempt_is_refused`. Break: in `src/body/renting.rs`, `wanted`, `if call.rows::<BoxRow>(&kinds::BOX, &[]).iter().any(|(_, row)| stands(row)) {` becomes `if false && call.rows::<BoxRow>(&kinds::BOX, &[]).iter().any(|(_, row)| stands(row)) {`.
- **cash leaves**: Only the box's own provider, in an act of its own, tells the word on its create. Guard: `tests/gpu_jobs/main.rs::money::the_word_on_a_create_is_heard_only_from_the_boxs_own_provider`. Break: in `src/body/renting.rs`, `up_told`, `if !call.cx.is_own_act_of(&row.provider) {` becomes `if false && !call.cx.is_own_act_of(&row.provider) {`.
- **cash leaves**: A claim rent is refused when the offer's maximum is above the ticket budget. Guard: `tests/rental_claim.rs::a_rent_whose_maximum_is_above_the_tickets_budget_is_refused` (in `host-node`). Break: in `src/body/renting/claim.rs`, `rent`, `if offer.maximum > bound.ticket.budget {` becomes `if false && offer.maximum > bound.ticket.budget {`.

## A unit that fails to arm (Thu 24 Dec 2026): it says why, and its attempt ends

- THE FIRST CARD PROOF placed its order, and attempt 1 stayed `Unconfirmed`, blocked by `gpu.attempt_unconfirmed` with
  no moment it would clear. The base host had made the slices and no service: systemd 262 refused the held service's
  `RestrictAddressFamilies=none` from `systemd-run` (`hosts/job-unit/README.md` says what was found, and how).
- THE SECOND CARD PROOF (24 Dec 22:26, RTX 4090, systemd 262) armed and ran both units and isolated the card, but the
  command in the card's unit exited 1: `libcuda.so.1` answered `CUDA_ERROR_OPERATING_SYSTEM (304)` because the empty
  `RestrictAddressFamilies=` blocked `AF_UNIX` too. A unit that names a card now allows
  `RestrictAddressFamilies=AF_UNIX` alone and closes host socket files with `InaccessiblePaths=-...` (leaving
  `/run/nvidia-persistenced` open); a unit with no card keeps `RestrictAddressFamilies=` unchanged
  (`hosts/job-unit/README.md`).
- A UNIT ITS HOST FAILED TO MAKE OR START never ran. The base host keeps what its host said, takes back what was made and
  records the end at no length; its scope tells the end, `gpu.never_started`, at the look-up, and after it the host's
  words (`ScopeLookedUp::said`). The attempt ends there and is never unconfirmed: the order goes on by the after rule,
  as for any end that never started. The words are a row of their own beside the attempt, `gpu.attempt_said`, written
  once, and `gpu.output.read` with no name answers them for the attempt asked for (`OutputsSeen::said`).
- AN UNCONFIRMED ATTEMPT names when its wait clears at the latest: `clears_at` of `gpu.attempt_unconfirmed` is the moment
  from which the Owner may write it off (`gpu.write_off.wait_ms` after it became unconfirmed, or after its output was
  owed when that came first), and the order's `earliest` with it. Its scope may still tell its end before then. A start
  the host cannot answer is such an attempt: the look-up decides it.
- NOT IN `kept_bytes.tsv` YET: a line for `ScopeLookedUp` and `OutputsSeen` with `said`. A line is read by the landed
  test `packs/forms-gpu/tests/kept_bytes.rs`, which this change does not touch; without `said` both forms keep the
  bytes of their lines.

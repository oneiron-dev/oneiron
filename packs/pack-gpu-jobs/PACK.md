# GPU jobs

This pack decides which machine runs a work order, and when.

- Pin a workload once (`gpu.workload.pin`): what runs, what it asks of a machine, the outputs it names. A pin is
  kept under its digest and is never changed; `gpu.workload.withdraw` stops new orders of it.
- Place an order (`gpu.order.place`): a pinned workload, a request (threads, memory, disk, devices, a named tool),
  an optional cutoff, limits and wishes. A workload that opens a network is placed with `gpu.order.place_open`,
  which asks first.
- Ask first where it would run (`gpu.machine.pick`): that places nothing, books nothing and spends nothing. The answer
  is the machine the rule takes, every machine that fits in the rule's order, and each that does not with every
  reason, each with the moment it was last heard. Ask for capabilities, leave machines out, or want one at home or a
  rented one. Name one machine, and it alone is answered, whether it fits or not.
- Say when a lead's job may start (`gpu.order.authorize`, with `options` beside the ticket): its kind, an estimate,
  now or in the hours, an end, the storage it needs, the machines it never runs on, a shorter wait or run than the
  ticket's, and a note. The kinds that `gpu.window.kinds` lists (none by default) wait for the daily hours of
  `gpu.window.hours`, 11:00 to 13:00 in Japan. The order stands under the same id meanwhile, holds nothing, and says
  why it waits and until when. A job whose end comes before the next opening and its estimate
  (`gpu.window.estimate_ms`, an hour, when it gives none) starts at once. The estimate stops nothing; the end does.
- Give an order that the operator approved for you by its name. `gpu.order.approved` says what stands of it, or that
  it can be submitted, and writes nothing; `gpu.order.submit` submits it once, with the note you keep as its request.
  Both answer at once: the job runs without you. The host says what was approved, so a program may call both, and can
  order nothing else by them.
- Read why an order waits (`gpu.order.read`): its state lists every reason, each a word of this pack, with the
  machine it is about and the earliest moment it could clear. While it waits for a card or behind another order the
  read also says where it stands: `waits_behind`, the order served before it, and `rule`, what put it there. That is
  `by_share` or `first_come` for its turn, `fit` when it waits for device memory to free, and `alone` when it waits for
  an order that takes a card alone or for an empty card. Where the turn is `first_come` only because the lane economy
  gave no answer, `why` holds the word it ended with.
- Say how an order takes a card, in each device claim of its request: `memory_mib` is the device memory it needs, and
  `sharing` is `Shared`, also when it is left out, or `Exclusive`. Orders that share run on one card together while
  what they state fits there; one that states nothing has the card to itself. An `Exclusive` one starts on an empty
  card, and nothing else starts there until it ends.
- Cancel an order (`gpu.order.cancel`): an open order is closed; a running attempt is stopped. By the key the
  order was placed under, in the place of its id: when no order stands under the key, nothing is placed.
- Learn whether an order stands under a key of your own (`gpu.order.by_key`): the order, or nothing. It places none.
- Learn which disk of a machine takes some bytes (`gpu.storage.fit`): every place asked for in order, and the first
  that fits. No room and no answer are two different words. `gpu.storage.check` refuses unless they fit.
- Note a run (`gpu.order.note`): what it is at, or what came of it, in your words, as long as you make it until
  `gpu.order.note_max_bytes` is set. The author and the time are yours and the call's; under one replay id a note
  stands once. A note ends no run and wakes no one.
- Read the history (`gpu.order.history`): the runs of this machine, or of all merged, the newest first, each with
  its waits, start, end, retry, pins, receipts and what was measured of it, and the notes on it. A measure nobody
  could read is empty, never zero. A machine not heard lately, a key that names no order and a lost row are each
  told apart. Ask for the next page with the `next` of the page before.
- Read what came home (`gpu.output.read`): the outputs an attempt declared, each with its length and hash, and what it
  ran on: the card it was given, by its id and its name, and the versions of the card's driver, of the kernel and of
  each tool it asked for. What its machine could not read is told as not read. An attempt whose machine failed to make
  or start its unit never ran: it ends at once, and this tells what the machine's host said of it (the command, how it
  ended and what it wrote). With a name, a stretch of that one output's bytes.
- Retire a lane from its boxes (`gpu.box.retire`): the request names the lane, which is the place of the call, and
  every box that maps it, and removes nothing itself. The files leave a box only after that box's own archive was
  read back and holds exactly the same files, and only where `gpu.box.retire.may` allows the read, the copy and the
  removal, each on its own. While work holds the lane at a box, or the box is down, the request waits there, for
  fourteen days; then it lapses and nothing was removed. While files are being removed at a box, no order of that
  lane starts there. No machine is let go with a lane.
- Let the pack retire by itself: on a mount marked `regular` in `gpu.box.retire.may` it takes a lane nobody uses, and
  of a mount for logs only the files that stayed unchanged for seven days; `disabled` lets it do so at a box that runs
  no work. A file that a process of the box still has open to write to stays, however old it is.
- Read how far each box is with it (`gpu.box.retire.read`): the request as it was made, and for each box what it
  waits for, what it may do, or the receipt of what it removed.
- See the warm trees on a machine's disks (`gpu.cache.inventory`), a page at a time: the volume of each, the room it
  takes, its last use, what holds it, and whether it would go and why. No answer: no report of the machine reaches you.
- Make room on a machine (`gpu.cache.prune`). A dry run says what would go and writes nothing. The Owner alone makes
  the request stand or takes it back; the Schedule makes it too, every `gpu.cache.every` (one hour). Trees idle for
  `gpu.cache.idle_ms` (three days) go first, then the least recently used while a volume is over `gpu.cache.cap_mib`
  (150 GiB). A tree in use, booked, being filled, wished for by an open order or inside `gpu.cache.protect_ms` (six
  hours) stays, and the answer says how far over the cap its volume then is. The machine checks each tree again
  before it removes it, and the list shows what came of it.

A launch is not an act of its own yet: the act the Gate judges is the serving loop's, and the entry of the pack
that fills `gpu.scope` is judged as an inner act with its own class. The same holds for a stop and for the
placing loop's let-go of a box; a rent is a person's own act (`gpu.box.rent`), and the amount in its frame is
the provider's quote, read first with `gpu.box.quote`.

Which waiting order is served next is one Setting, `gpu.rank.rule`. `by_share`, the default: the orders of no lane
first, then those of the lane that has used the smallest part of its allowance (`lane.allowance`) in its period, by the
time its orders ran. `first_come`: by class, then the fewest running of the workload, then the oldest, which is also
the order inside one lane and wherever no allowance is set. The lane economy says what each lane has used
(`lane.share_used`). While it does not answer, for it is not installed or its new version waits for the Owner, every
order stands as `first_come` puts it.

An order holds no device and no money while it waits. A machine runs work while `gpu.machine.execution` is `on`
there, which it is until the Owner says otherwise; until he sets a list, it takes every work role and every
workload. No number bounds a workload's arguments, outputs or device claims, and neither pressure nor free memory
closes a machine, until the Setting for it is set. A rented box is asked for only under an account that
`gpu.rent.accounts` names, and only from a line that can pay the quote. A box that was asked to go and that its
provider still shows is asked again after `gpu.rent.down_again_after_ms` (two minutes), for as long as it is shown;
its row counts the requests. A request that waits for the Owner's yes is one ask for its box: no second one is sent
while it waits.

Accounts that are paid by a grant (`gpu.pool.accounts`) are one pool. A person says what they want of it
(`gpu.pool.ask`): one runtime, or one that the watch keeps filled. One machine carries the pool, the one
`gpu.pool.carrier` names: it reads each account, and asks at most once in `gpu.pool.ask_gap_ms` at one account,
whoever asked for it, under units that the line's issuer already holds. An ask whose outcome is not known is looked
up by its key and never made again. `gpu.pool.read` shows each account with its grants, each beside the age of its
reading, and why nothing is asked there now. A grant that ended, an old reading and any chance of a charge in money
start nothing.

A job its lead authorised (`gpu.order.authorize`) may run on a card of the pool in the place of a machine of the
vault. The person its ticket names as carrier books it, once (`gpu.card.book`): on a runtime of its own at one
account; on the card its lane has claimed (`gpu.card.claim`: at once or not at all, for `gpu.card.claim_ms` when it
names no time); or on any free card the pool holds, when its company's turn comes. The turn is the company's that had
the least time on those cards, and there the job's that waited longest, for up to `gpu.card.wait_ms`. Only the first
way asks for a runtime. A refusal is asked again at the same account and nowhere else, and a job whose own runtime
lacked something it needs asks for no other. The options its lead bound to the ticket hold there too: the hours it
waits for, its end, and a shorter wait or run. A job that names a machine, a disk, a cap or a role, or that needs an
open network or a machine to itself, is not booked: no pooled card keeps it to that.

A job starts once, and only where the account is allowed, the worker enforces every bound the workload requires, the
card fits and lasts, `gpu.card.data` lets the company's files go there, and the state a job saves is kept. Whatever is
missing holds the job and is named; it is never started under less, and it leaves the card to the others meanwhile.
`gpu.card.withdraw` takes a job back, with a reason, and `gpu.order.cancel` ends it in the kind it names. One that has
not started never does. One that runs is over when its worker has stopped it, and is asked to stop at its cutoff too.
`gpu.pool.read` shows each booking with the rate of its card, how long it held it, its units and what came home. A job
that never ran has no units of its own; what a runtime cost that was asked for it alone stands beside it, as the issuer
settled it. Such a runtime is let go once every file is home.

# meetings

Tends a meeting. It decides which calendar events are meetings, renders a short brief before one, records what happened
after it (held, no show, cancelled before the start, unknown) from evidence or from the owner's answer, and keeps a
drafted follow-up that a person approves before it is sent through mail (not built yet).

What makes a meeting: an attendee shown to be outside the vault, or the owner's opt-in. `calendar.read` does not yet say
of an attendee that it is the vault's own, so no attendee counts as outside yet: only an event the owner opted in is a
meeting today, and it is armed in the opt-in's own commit.

Silence is unknown, never held. The owner's answer stands over a machine's claim; the machine's claim stays readable.
The owner's newest answer is his answer: an `unknown` of his after a `no_show` clears it.

Only an Owner answers for a meeting (`meetings.outcome.answer`) or opts one in (`meetings.opt_in.set`), in an act of his
own: no role preset holds the two verbs, and a Grant of them to anyone else lets that person's call reach the pack and be
refused (`meetings.not_the_owner`; an agent's is refused `meetings.not_a_person`). The answer is taken from the end of
the meeting plus the grace (`meetings.outcome.grace_secs`); a later correction stays open. Both name the event as their
source and are written at the event's place. The pack counts such a claim only when Memory's stamp says an Owner wrote
it in person: a claim stated through Memory's own door by anyone else changes nothing here.

Only an Owner in person records a machine's outcome by hand (`meetings.outcome.record`): anyone else's record would count at no head, so no preset grants it and the body refuses it, `meetings.record_not_counted`, before anything is written. It takes one kind of evidence in this build: a believed `calendar.status`
claim about the event that says it was cancelled on an explicit basis (an imported cancel, the owner's, a booking's) at a
moment before the start, in the publisher's hand (an import, a tool's output, or an Owner's own cancel). A transcript
or a provider's no-show waits for `source-import`. A claim that lands proposed waits for a person's accept: it settles
nothing and stops no question. An event calendar shows as proposed (an import not yet approved) is no meeting.
The head counts a machine's outcome only as this build earns one: cancelled before the start, written by the pack's own
hearing or an Owner in person, while the status it cites still earns it when it is read. One an agent or a member
records is kept but counts nothing until the core can tell which verb wrote a claim. A cancel heard after the owner
answered is kept beside the owner's answer, which stays the head.

When calendar gives no answer to a read (switched off, for one), nothing is concluded: a timed job tries again a minute
later, then after twice as long each time, an hour at most; the question rests unknown once the catch-up window after
its moment has passed. The hearing of a change is refused, so the core tells the change again until calendar answers.

The Settings: a value outside its range reads as the key's default: the re-ask hour 0 to 23, the word cap 1 to
4,294,967,295, the catch-up and rested windows 1 to 2^53 - 1 seconds, the lead and the grace any whole number of
seconds that is not negative. A firing early under the lead or the grace in force when it fires arms again for that
moment.

The two jobs are armed and fire on the home machine. A watch made on a paired machine that is not the home does not
fire there.

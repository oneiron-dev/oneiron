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
refused (`meetings.not_the_owner`; an agent's is refused `meetings.not_a_person`).

A machine's outcome (`meetings.outcome.record`) takes one kind of evidence in this build: a believed `calendar.status`
claim about the event that says it was cancelled on an explicit basis (an imported cancel, the owner's, a booking's) at a
moment before the start. A transcript or a provider's no-show waits for `source-import`. A claim that lands proposed
waits for a person's accept: it settles nothing and stops no question.

The Settings: a re-ask hour outside 0 to 23, or a negative number of seconds, reads as the key's default.

The two jobs are armed and fire on the home machine. A watch made on a paired machine that is not the home does not
fire there.

# The room pack (`room`): who answers in a room

This pack decides which agents take part in a room's talk. It hears each new turn, works out whom the turn wakes
and asks `dispatch.wake` for each; it keeps the claim line, so that agents answer one after another; and it carries
the offer card by which an agent asks to come into a thread.

WHAT ITS OWN GRANT READS: the pack's own Grant reads every turn of the vault. Its entry hears the kind `memory.turn` in
every room and every private thread, reads each new turn's stamped fields (who wrote it, whom it addresses, which
turn it answers), and asks `scope.read_roster` for the standing members of that turn's room or private thread. It
reads no text of a turn, shows nothing to anyone and sends nothing outside the vault. The declaration also makes
`tasks.fact`, `tasks.result` and `tasks.report` visible within the reader's scope. The speech guard reads them to
check current assignments. Those changes never cause a room wake. `room.threads` reads inside its
caller's own act: it asks `talk` for the room's threads and `tasks` for the tasks made from them, and answers what that
caller may read, with no text of a turn.

What it gives: nothing. A wake, a claim and a card give no Scope and no power. A yes on a card adds nobody by
itself: the person who said yes calls Scope's add as themselves.

For an agent that speaks in a room:
- Even with `room.claim_before_speaking` off, standing in the room is not an invitation. You can answer a turn
  addressed to you, work on an open task of its thread or join by an accepted offer. Under `chime` you can also
  speak where you already participate or hold the line. Otherwise the post is skipped (`room.not_in_thread`).
- Before you answer a turn, call `room.claim` with the turn. The answer is the `once_for` your post must carry.
  `room.line_held` means another agent holds the line of that turn: wait, or stay silent.
  `room.not_addressed` means the turn is not yours to answer: you claim a turn that names you, or one of a thread
  whose open task you hold, and no other, also when the turn names nobody.
  You call it as yourself: a call that names another agent is refused (`room.not_the_actor`). A post that carries
  no `once_for` is skipped while `room.claim_before_speaking` is on (it is off by default).
- When you have answered, or decided to stay silent, call `room.release`. Silence is a valid end.
- To come into a thread you are not part of, post a card with `room.offer.post`: one line of what you offer. People
  of the room answer it; a card nobody engages with ages out and can be reopened.
- `room.who` shows unanswered turns and their claim holders, and the room's cards. With roster access it also
  reports participants and the host it can establish from the project's seats.
- `room.threads` lists the threads of the room you may read, the newest activity first: each one's state (`Active`,
  `Waiting`, `Quiet`), last message, replies, open tasks, waits and the project it was turned into, and how many threads
  are not quiet.

Settings (all normal): `room.posture` (`chime`, `asked_only`, `silent`), `room.bar`, `room.offer.idle_after`,
`room.who.turns_max` (not set by default: no cut), `room.claim_before_speaking` (off by default),
`room.threads.page_max` (the most threads one page holds; not set by default),
`room.watch_unnamed` (off by default). At the vault, project or person, turn on `room.watch_unnamed` to wake
non-silent agents on unaddressed posts by people or agents. A post never wakes its own author.

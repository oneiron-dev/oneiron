# linkedin

How LinkedIn is spoken to: a member's own LinkedIn account, signed in in a seat of the box (the browser-automation
pack). It fills the platform port of the channels pack. A send through `channels.send` reads the conversation, types
the words and presses the seat's send control under the Gate's ask; it counts only when the conversation, read back,
shows a message of this seat with these words that was not there before. Without that proof the delivery is unknown
and nothing is pressed again.

To use it: bind the account as a delegated address (`identity.bind`), open a seat (`browser.open`), sign in to
LinkedIn in it yourself (`browser.takeover.take`, then `browser.takeover.release`), and name the seat for the address
with `linkedin.seat.set { identity, seat }` at the place you send from. The seat is pressed only in sends made for you.
Before a send, the seat shows the conversation (the pack does not open it yet). The pack never reads, keeps or logs
your password or session; when the session ends, a send is refused `linkedin.session_ended`: sign in again.

Defaults, each with its reason, each yours to change: no send to a list of people in one act (`linkedin.sweeps`,
off: LinkedIn restricts an account that writes to many people at a machine's pace). LinkedIn also restricts an account
that sends more than about 15 messages or 15 requests to connect a day: set the two rows `pace_rows()` gives in
`delivery.pace` (the pack cannot bring them itself yet).

A send is `delivered` only when the conversation, read back, shows it as this seat's new message; until the box's look
names a message's sender and id, the read-back cannot tell, and you are asked. Nothing is pressed twice.

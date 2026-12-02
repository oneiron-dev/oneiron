# linkedin

How LinkedIn is spoken to: a member's own LinkedIn account, signed in in a seat of the box (the browser-automation
pack). It fills the platform port of the channels pack. A send through `channels.send` reads the conversation, types
the words and presses the seat's send control under the Gate's ask; it counts only when the conversation, read back,
shows a message of this seat with these words that was not there before. Without that proof the delivery is unknown
and nothing is pressed again.

To use it: bind the account as a delegated address (`identity.bind`), open a seat (`browser.open`), sign in to
LinkedIn in it yourself (`browser.takeover.take`, then `browser.takeover.release`), and name the seat for the address
with `linkedin.seat.set { identity, seat }`. The pack never reads, keeps or logs your password or session.

Defaults, each with its reason, each yours to change: at most 15 messages and 15 requests to connect a rolling day
(a row of `delivery.pace`: LinkedIn restricts an account that sends more); no send to a list of people in one act
(`linkedin.sweeps`, off); the first inbox read goes back 7 days (`linkedin.inbox.first_read`).

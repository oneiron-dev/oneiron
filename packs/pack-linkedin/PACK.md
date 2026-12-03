# linkedin

How LinkedIn is spoken to: a member's own LinkedIn account, signed in in a seat of the box (the browser-automation
pack). It fills the platform port of the channels pack.

WHAT IT DOES TODAY: it names the seat your LinkedIn address is signed in at, and it reads the conversation your seat
shows: it hands on only the messages of other members that carry LinkedIn's own ids, read from the conversation's
own part of the page (a sidebar, a header or a profile beside it is never a message or a member of the thread). A
message LinkedIn's page shows without its own id is not handed on, and the reading stops before it. A page whose
conversation the pack cannot find is not read at all (`linkedin.conversation_not_shown`).

WHAT IT REFUSES TODAY: it SENDS NOTHING. A message and a request to connect are refused `linkedin.send_not_offered`
before the seat is touched: nothing is typed, pressed or written down. Why: the box cannot yet tie a press to the exact
words and people you approved, and the send is not yet built as steps that each wait for the box's outcome; the
pack's design of the send (below) waits for those.

The send as designed, when it is built: a send through `channels.send` first proves who sends (your own live
delegated LinkedIn address, the seat you named, your account signed in on the page), checks that the people the
conversation shows are exactly the approved recipients, writes down what it is about to do, types the words and
presses the seat's send control under the Gate's ask. It counts only on proof that this press made the message.

To use it:
1. Bind the account as a delegated address of yours (`identity.bind`).
2. Open a seat (`browser.open`) and sign in to LinkedIn in it yourself: `browser.takeover.take { seat }`, type the
   password and the second factor, then `browser.takeover.release { seat, signed_in: Some("https://www.linkedin.com") }`.
3. Name the seat for the address with `linkedin.seat.set { identity, seat }` at the place you send from. The seat is
   pressed only in sends made for you. `linkedin.seat.unset { identity }` takes it back on every machine of the vault.

What you grant: the pack asks the core's whole read of your notes (`memory.read`), only so that the box will name your
own seat to it (the box shows a seat row to a reader of its run's record); its body reads no other row. Every look
of the seat already shows the pack your LinkedIn pages; a narrower grant for one seat waits for the box.

Before a send, the seat shows the conversation (the pack does not open it yet). The pack never reads, keeps or logs
your password or session; when the session ends, a send is refused `linkedin.session_ended`: sign in again. A request
to connect carries no note yet.

Defaults, each with its reason, each yours to change: no send to a list of people in one act (`linkedin.sweeps`,
off: LinkedIn restricts an account that writes to many people at a machine's pace). LinkedIn also restricts an account
that sends more than about 15 messages or 15 requests to connect a day: set the two rows `pace_rows()` gives in
`delivery.pace` (the pack cannot bring them itself yet).

# delivery

The rule of delivery. A send that the Grant covers, and whose ask (if any) was answered, still meets one question:
does it go now, in a quieter form, later, or not at all because it repeats what was just sent?

- `delivery.window` (a person's own Setting, and the vault's): the hours and states (busy, focus, driving, asleep) in
  which a send that interrupts them is made quiet or waits for the window's edge. The lists at the vault and at the
  person are read together. A zone is `UTC` or a fixed offset (`+09:00`); a span with no zone is read at the `offset`
  it carries (minutes east of UTC), or as UTC with none. A zone's name (`Asia/Tokyo`) is read at the offset the member
  carries, with the window's nominal end, so it is an hour off across summer time until the core walks a zone's own
  offsets; a name without `offset` gives no local minute, and the span then holds an interrupt with no known end and
  is named. No window ships: with none, nothing is held; a window row that cannot be read holds the whole day.
- `delivery.repeat.cooldown`: the same thing to the same person on the same channel inside this many seconds is
  dropped with a receipt (default 86,400; 0 is off). A send that failed suppresses nothing.
- `delivery.pace`: rows a sender brings (a platform's own terms, each with its reason): at most N sends in a period and
  a least gap between two. Over a row the send waits; the sender may send it anyway after the warning.
- `delivery.judge`: what would happen now to a send that would reach you: now, quieter, or held to the window's edge;
  the key of the row that decides it; and each member of your list that does not read, with the word that says why.
  A send whose moment you pick yourself is not held, and the row that would hold it is still named. About another
  person it refuses (`delivery.window_not_readable`): their window is not readable by this pack.

Built today: `delivery.judge` for oneself, over `delivery.window` and `delivery.window.closed`. The hook before a send
(`mail.message.send`; `channels.send` waits until the channels pack is installed) lets every send go as the Gate
allowed and writes no note: a window says when its owner may be interrupted, and this pack is not yet handed the
receiver's window, only the sender's. An email send is ambient: a window never holds it. It holds, makes quiet, drops
and paces nothing yet; the cooldown and the pace rows are declared but not applied.

This pack never grants and never refuses a send for a platform's terms. It keeps no row and no count.

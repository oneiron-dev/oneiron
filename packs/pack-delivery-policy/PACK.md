# delivery

The rule of delivery. A send that the Grant covers, and whose ask (if any) was answered, still meets one question:
does it go now, in a quieter form, later, or not at all because it repeats what was just sent?

- `delivery.window` (a person's own Setting): the hours and states (busy, focus, driving, asleep) in which a send that
  interrupts them is made quiet or waits for the window's edge. No window ships: with none, nothing is held.
- `delivery.repeat.cooldown`: the same thing to the same person on the same channel inside this many seconds is
  dropped with a receipt (default 86,400; 0 is off). A send that failed suppresses nothing.
- `delivery.pace`: rows a sender brings (a platform's own terms, each with its reason): at most N sends in a period and
  a least gap between two. Over a row the send waits; the sender may send it anyway after the warning.
- `delivery.judge`: what would happen to a send to this person from this address now. About another person the wait is
  given as a band, never as a time of their window.

This pack never grants and never refuses a send for a platform's terms. It keeps no row and no count: counts are read
from the delivery rows of the packs that send.

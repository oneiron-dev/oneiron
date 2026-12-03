# egress

The owner's own rules where content leaves the vault. It ships no rule: with no rule in force nothing runs.

- Before a send (`mail.message.send`, `channels.send`) the hook `egress.before_send` reads the rules in force at the
  act's place. It is not handed the words of the send, so it judges no send by its content and no pattern is a hit.
  Until it is, a `decide` pattern that stops, holds, writes again or routes to help, and a rule that holds when not
  judged, refuse EVERY send at that place: the refusal names the entry and its key (`egress.patterns` or
  `egress.rules`) and says the send was not judged. A `decide` pattern that warns and a rule that delivers when not
  judged let the send go with a note that names them. No row of `egress.help` is written for a send. Nothing in force,
  the guard off or the send out of `egress.reach`: the send goes.
- A pack that shows a text and does not send it through a verb calls `egress.judge` with the text and shows it only
  when the verdict says `deliver`: patterns are judged against the text. A verdict that routes to help needs the row
  the text comes from (`about`) and writes a row of `egress.help` (no text) that the trusted-contact pack hears.
  `egress.help.read` reads such a row; its power is the Owner's until he gives it.
- The rules are the Owner's: `egress.rules` (a rule in plain words and what to do), `egress.patterns` (a regular
  expression and what to do), `egress.reach` and the switch `egress.on`. All four are risky: only the Owner changes them.
- A verdict only narrows. It grants nothing and changes no text.

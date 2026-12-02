# egress

The owner's own rules where content leaves the vault. It ships no rule: with no rule in force nothing runs.

- Before a send (`mail.message.send`, `channels.send`) the hook `egress.before_send` reads the rules in force at the
  act's place. It is not handed the words of the send, so it does not judge a send by its content. A `decide` pattern
  that stops or holds refuses EVERY send at that place, and the refusal names the pattern and `egress.patterns`. A rule
  in words is not judged (no scorer) and goes by its own `when_not_judged`: `deliver`, the send goes with a note that
  names the rule; `hold`, the send is refused and the refusal names the rule and `egress.rules`. Nothing in force: the
  send goes.
- A pack that shows a text and does not send it through a verb calls `egress.judge` with the text and shows it only
  when the verdict says `deliver`: patterns are judged against the text. A verdict that routes to help needs the row
  the text comes from (`about`) and writes a row of `egress.help` (no text) that the trusted-contact pack hears.
  `egress.help.read` reads such a row; its power is the Owner's until he gives it.
- The rules are the Owner's: `egress.rules` (a rule in plain words and what to do), `egress.patterns` (a regular
  expression and what to do), `egress.reach` and the switch `egress.on`. All four are risky: only the Owner changes them.
- A verdict only narrows. It grants nothing and changes no text.

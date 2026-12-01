# egress

The owner's own rules where content leaves the vault. It ships no rule: with no rule in force nothing runs.

- Before a send (`mail.message.send`, `channels.send`) the hook `egress.before_send` judges the rules in force at the
  act's place: a stop is a refusal that names the rule, a hold is an ask, a warning goes on with a note.
- A pack that shows a text and does not send it through a verb calls `egress.judge` with the text and shows it only
  when the verdict says `deliver`. A verdict that routes to help writes a row of `egress.help` (no text) that the
  trusted-contact pack hears.
- The rules are the Owner's: `egress.rules` (a rule in plain words and what to do), `egress.patterns` (a regular
  expression and what to do), `egress.reach` and the switch `egress.on`. All four are risky: only the Owner changes them.
- A verdict only narrows. It grants nothing and changes no text.

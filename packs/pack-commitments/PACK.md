# commitments

Promises made to someone. A promise says who owes, to whom, what, by when (once, every period, a count in a week)
and how strong it is (an intention, a decision, a commitment). Only a commitment comes due.

- `commitments.make` states a promise; its first occurrence and its deadlines are armed in the same commit. A
  promise found by extraction, and one an agent states about what someone else owes, is a proposal: it is in
  force only after a person opens it. A promise is made not yet open only as a proposal or as the draft of a
  signing document.
- `commitments.open` opens a promise stated as not yet open. `commitments.replace` replaces an open one by an
  open one with the same debtor, the same counterpart and the same strength; any other replacement is the
  counterpart's own call.
- `commitments.keep` says one occurrence was kept and names a row the vault holds that shows it (no row of this
  pack). A person keeps; what an agent says was kept closes nothing.
- `commitments.release` releases an open promise on the word of the one it is owed to: their own call, or a
  record they wrote whose field `commitments.releases` holds the promise's id. The one who owes never ends what
  they owe. A draft not yet open is released by its maker or by the one it would be owed to; a proposal by a
  person.
- `commitments.link` names the task that works for an open promise; a result of that task, from its holder,
  keeps the open occurrence.
- `commitments.get`, `commitments.occurrences`, `commitments.ledger` read.

When an occurrence passes "coming due", "due" and "lapsed", one `commitments.due` row is written for each. The
pack sends nothing and wakes nobody: whoever reminds hears those rows.

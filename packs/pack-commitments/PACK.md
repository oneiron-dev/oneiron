# commitments

Promises made to someone. A promise says who owes, to whom, what, by when (once, every period, a count in a week)
and how strong it is (an intention, a decision, a commitment). Only a commitment comes due.

- `commitments.make` states a promise; its first occurrence and its deadlines are armed in the same commit. A
  promise found by extraction is a proposal: it is in force only after a person opens it.
- `commitments.open` opens a promise stated as not yet open; `commitments.replace` replaces an open one.
- `commitments.keep` says one occurrence was kept and names a row the vault holds that shows it.
- `commitments.release` releases an open promise on the word of the one it is owed to: their own call, or a
  record they wrote whose field `commitments.releases` holds the promise's id. A promise not yet open needs no word.
- `commitments.link` names the task that works for an open promise; a result of that task, from its holder,
  keeps the open occurrence.
- `commitments.get`, `commitments.occurrences`, `commitments.ledger` read.

When an occurrence passes "coming due", "due" and "lapsed", one `commitments.due` row is written for each. The
pack sends nothing and wakes nobody: whoever reminds hears those rows.

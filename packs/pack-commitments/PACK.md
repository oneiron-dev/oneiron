# commitments

Promises made to someone. A promise says who owes, to whom, what, by when (once, every period, a count in a week)
and how strong it is (an intention, a decision, a commitment). Only a commitment comes due.

- `commitments.make` states a promise; its first occurrence and its deadlines are armed in the same commit.
- `commitments.open` opens a promise stated as not yet open; `commitments.replace` replaces it with another.
- `commitments.keep` says one occurrence was kept and names a row the vault holds that shows it.
- `commitments.release` releases a promise on the word of the one it is owed to (a row that person wrote).
- `commitments.link` names the task that works for a promise; a result of that task, from the one who accepted
  it, keeps the open occurrence.
- `commitments.get`, `commitments.occurrences`, `commitments.ledger` read.

When an occurrence passes "coming due", "due" and "lapsed", one `commitments.due` row is written for each. The
pack sends nothing and wakes nobody: whoever reminds hears those rows.

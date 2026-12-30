# budget: line notices and signed provider limits

## Provider limits
Each verb needs its own power. The limits are kept in the vault, not in a Setting.

- `budget.limits.change` takes one signed `Change` from a person calling directly for themselves. Start at
  revision 1 for a source and place; each later revision names the act it replaces. Only an Owner may widen
  limits. The verb appends the accepted entry to `budget.limits` and returns it. Replaying the same act returns
  the entry without adding it twice.
- `budget.limits.read` takes no arguments (`()`) and returns a `Snapshot` with every entry in acceptance order,
  including superseded entries. A malformed frame or non-empty arguments are refused as `budget.input_unreadable`.

## As a line runs low
The `budget.level` hook runs after `BudgetHit` on a hold or a settle. It compares held plus spent with the
line's cap. A level only tells: the hold, the count and the cap are Line's.

- `budget.levels` is the one Setting. A person's list takes precedence over the project's, then the vault's.
  Each entry has a distinct `share` (0 to 100 percent), a `word` and `tells` (`nobody`, `agent` or
  `agent_and_payer`). The defaults are quiet at 50%, `plan` for the agent at 80% and `land` for the agent
  with a notice owed to the payer at 95%. Only `plan` and `land` supply words for an agent note.
  A missing, empty or unreadable list uses just the last default.
- If several levels are crossed together, the hook adds a note for the agent from the highest new level
  that has words. It enqueues `budget.tell` for the core alone to run. This records each new share once per line,
  period and cap in `budget.told`. It marks a payer notice as owed; it does not send one.

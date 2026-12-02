# budget: what is said, and to whom, as a line runs low

At each level of a line's cap (default 50, 80 and 95 percent of held plus spent) this pack gives the working agent the
level's words: `plan` at 80, `land` at 95; at the last level the line's payer is owed a notice. A level only tells: the
hold, the count and the cap are Line's, and work is refused by the cap alone.

- `budget.levels` (Setting, a list): each entry a share of the cap in percent, a word and who is told.
- No verb of this pack is yours to call: `budget.tell` is the pack's own work, which the core runs after a level is
  passed. A read of what is left of your own line (`budget.left`) is not offered yet.

# budget: what is said, and to whom, as a line runs low

At each level of a line's cap (default 50, 80 and 95 percent of held plus spent) this pack gives the working agent the
level's words once in the line's period: `plan` at 80, `land` at 95, and tells the payer at the last level. A level only
tells: the hold, the count and the cap are Line's, and work is refused by the cap alone.

- `budget.left` (read): what is left of the line your own work is paid on: the cap, what is held, what is spent.
- `budget.levels` (Setting, a list): each entry a share of the cap in percent, a word and who is told.
- `budget.show` (Setting): whether an agent is shown what is left of its line.

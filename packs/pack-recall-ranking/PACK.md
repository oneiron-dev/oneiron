# recall

Ranked search: the rows of the vault that bear on a question, best first, and what was left out and why.

- `recall.ask` takes a question (its words, and a vector if you have one), the place to search (name it in the
  call's frame), and how hard to work: `light`, `medium`, `high`, `xhigh`, `max`, or `call` for a live call. It
  answers the rows, each with its key, version, kind, place, the rows it was written from, its score and its words.
- A row longer than `recall.passage_tokens` (256 tokens unless the Owner set another number; 0 is whole rows), or than
  your whole budget, comes as a passage: the piece of its words that bears on the question. `served_as` then says for
  each row, in their order, whether its text is `Whole` or a `Passage`, and a `Passage` carries the reference that
  opens the whole: hand it to `recall.step` as `Expand`, no handle needed. A reply with no `served_as` holds whole
  texts only. When the words around a passage matter to the answer, open the whole first.
- To ask how a thing went over time, name `spread_stretches`: the matching rows come from across so many stretches of
  time, the best of each in turn, and not from where the most of them are; the reply says over how many. A `window` is
  cut into so many equal parts. Leave it out when you want the best rows, wherever they stand.
- The reply has a mark: `full`; `degraded` (a read or a model stage was not made: the reply names which and why);
  `abstained` (nothing bears on the question: no row is served, never an invented one);
  `skipped` (the reader's budget is `none`). Nothing found is an empty list with its reason.
- `recall.step` is one step of your own loop: search, continue (the next rows), widen (twice the rows), drill (the
  rows a served row was written from), expand (the whole words of a row served as a passage), stop. Hand each step the
  handle the last one answered.
- Name the people the answer will be shown to in the frame's audience: rows they may not read are left out.
- Ask for `rows` you need (0 or more than 1,000 serve at most 1,000, and the reply says so); `txt`, `md` or `json`
  gives the rows as text. A search by time reads at most 8,192 rows of each table, in key order: in a window that
  holds more, the rows past them are dropped by key, not by nearness (the newest may be among them), and the reply
  names the ceiling. The reply is cut to the reader's budget in tokens (`reader_tokens`, else `recall.reader_budget`;
  0 is no cut), which counts the words served, a passage's as a passage's; a row past it is named in `cut`, and a
  `continue` offers it again in its rank order, unless nothing of the row fits the whole budget (then it is passed
  over). A reply whose every row the budget cut is `degraded`, empty for `filter_matched_none` with a hint to
  raise the budget. When the vault's budget is `none`, no number of yours searches.
- An entity is served by its label; its document is a read of its own.
- A claim the vault replaced, withdrew or has not approved is never served: it is named in `cut` with its reason. A
  claim whose body does not decode is not served either, and is named nowhere.
- A message found by its words comes back as its turn.
- With `recall.capture.runs` on (off by default until run rows are pruned), each ask that is not skipped names its
  `run`, and the machine that ranked keeps one run row for it (which act, and when; no word of the question or of a
  row). A run may have no row: the core can land an ask without its later work. A `deadline_ms` cuts the plan by the time the ask has spent: the reply is then
  `partial` and says so.

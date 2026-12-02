# recall

Ranked search: the rows of the vault that bear on a question, best first, and what was left out and why.

- `recall.ask` takes a question (its words, and a vector if you have one), the place to search (name it in the
  call's frame), and how hard to work: `light`, `medium`, `high`, `xhigh`, `max`, or `call` for a live call. It
  answers the rows, each with its key, version, kind, place, the rows it was written from, its score and its words.
- The reply has a mark: `full`; `degraded` (a read or a model stage was not made: the reply names which and why);
  `abstained` (nothing bears on the question: no row is served, never an invented one);
  `skipped` (the reader's budget is `none`). Nothing found is an empty list with its reason.
- `recall.step` is one step of your own loop: search, continue (the next rows), widen (twice the rows), drill (the
  rows a served row was written from), stop. Hand each step the handle the last one answered.
- Name the people the answer will be shown to in the frame's audience: rows they may not read are left out.
- Ask for `rows` you need; `txt` or `md` gives the rows as text.

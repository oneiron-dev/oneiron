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
- An ask runs by a plan. Each effort is one; hand in `plan` to have the question searched by yours instead. It is data,
  written out in the call and kept nowhere, so you can try one. This one finds rows by the question and by words of its
  own, walks three links from the five best, and serves ten:

```json
{"Written": {
  "name": "two questions, then three links",
  "rounds": [
    {"gather": [
       {"read": "recall.arm.words"},
       {"read": "recall.arm.words", "named": "the boat", "question": "boat mooring", "weight": 500}],
     "process": {"Fixed": {
       "operations": ["Floors", {"Blend": {}}, {"Cut": {"rows": 5}}],
       "next": {"Again": {}}}}},
    {"gather": [{"read": "recall.arm.walk", "with": {"links": "3"}}],
     "process": {"Fixed": {
       "operations": [{"Blend": {}}, {"Cut": {"rows": 10}}, {"Pack": {"tokens": null}}],
       "next": "Return"}}}
  ]
}}
```

  - A round makes its legs in order (`gather`); what they find joins one set. Its process says what is done to the set,
    in order, and what comes `next`: `"Return"`, `"Nothing"` (the reply abstains) or `{"Again": {}}` (the next round).
  - The reads: `recall.arm.words`, `recall.arm.vector` (by the vector you hand in, else by the one the vault's own
    embedder makes of the words), `recall.arm.time` (in a window), `recall.arm.walk` (its own word is `links`). A leg
    may say its own `question`, `kinds`, `inside` (places), `seeds`, `window`, `rows` and `weight` (thousandths); what
    it leaves out is the ask's, and it never looks wider than the ask. Two legs of one read in one round need names of
    their own (`named`).
  - The operations: `"Floors"`, `{"NearestNow": {"both_clocks": false}}`, `{"Blend": {}}`, `{"Rerank": {"rows": 30}}`,
    `{"Order": {"rows": [..]}}`, `{"Cut": {"rows": 10}}`, `{"Pack": {"tokens": 2000}}`, `"ByTime"`. A number you say in the
    call wins over the plan's, the plan's over the vault's; none passes the reader's budget. A spread over time you ask
    for is made before the last cut.
  - The reply's `plan` names it and says how many rows each leg found. A plan that does not hold together is refused
    `recall.plan_unfit` with the round and the reason, and nothing is read.
  - Not run yet: the read of another pack (the leg is left out) and a `Program` (the effort's own plan answers); the
    reply is then `degraded` and names the step under `not_run`. A saved plan is refused. Another pack's read will need
    every holder on the way to hold that read: you, the agent whose window the ask is made in, and this pack.
  - Left out, by name, while the form keeps their places: weights learned from use (`Blend`), a learned choice of the next
    read (`next`), the rerank (`Rerank`), a second question written by a model (a leg's `question`).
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

# recall

Ranked search: the rows of the vault that bear on a question, best first, and what was left out and why.

- `recall.ask` takes a question (its words, and a vector if you have one), the places to search (`inside`), and how
  hard to work: `light`, `medium`, `high`, `xhigh`, `max`, or `call` for a live call. It answers the rows, each with
  its key, version, kind, place, the rows it was written from, its score and its words.
- `recall.prewarm` searches a draft locally and caches the result in RAM for up to 25 seconds for the same reader and scope.
- `recall.stats` reads corpus statistics without a plan, a saved run or any writes. Send `{}` for the place of the
  call, or `places` (up to 32) to count inside their union. Only rows you and your audience may read contribute.
  `tables` (up to 16 names, empty for all indexed tables) selects the word corpus only. `word_documents` counts
  indexed rows; `mean_length_milli` is their mean indexed length in thousandths of a token (zero for none).
  `term_df` counts documents containing each distinct string in `terms` (up to 64 strings of 256 bytes each),
  including a zero for an absent term. Keep the call within 64 KiB.
  `visible_counts` reports `entities`, `claims`, `records` and `edges` whether indexed or not. `count_cap` limits
  each count separately (default 10,000; maximum 50,000). At the limit `visible_counts.capped` is true. A deadline
  can stop the read early (`deadline_hit`). `complete` means the word counts finished (`word_stats_complete`)
  and neither a cap nor the deadline cut the table counts.
- `inside` is a list of places. Name some, and only rows that stand in one of them, or further inside one, are served;
  no other row moves a score or a count. It narrows what you may read and never widens it: a place you may not read
  answers as an empty one. Name none, and the search goes through all you may read, wherever you ask from; where the
  Owner set `recall.inside_default` to `frame_place` (it is `everything` at first), it stays inside the place your call
  names in its frame, unless you name others. To continue, widen or drill stays inside the places of the ask.
- A row longer than `recall.passage_tokens` (256 tokens unless the Owner set another number; 0 is whole rows), or than
  your whole budget, comes as a passage: the piece of its words that bears on the question. `served_as` then says for
  each row, in their order, whether its text is `Whole` or a `Passage`, and a `Passage` carries the reference that
  opens the whole: hand it to `recall.step` as `Expand`, no handle needed. A reply with no `served_as` holds whole
  texts only. When the words around a passage matter to the answer, open the whole first.
- To ask how a thing went over time, name `spread_stretches`: the matching rows come from across so many stretches of
  time, the best of each in turn, and not from where the most of them are; the reply says over how many. A `window` is
  cut into so many equal parts. Leave it out when you want the best rows, wherever they stand.
- To get only what one kind of writer wrote, name `writer_classes`: `Human`, `Agent`, `Outside`, `Core`, `Machine`, one
  or more. The class of a row is the one the vault proved when it was written, whatever the row says of itself. Every
  read holds to it, and so does each step that goes on from the ask; rows of others take no place in the reply.
- With `include_vectors` the reply carries in `vectors`, for each row in their order, the vector the vault keeps of it
  and the id of the space it was made in, or nothing for a row that has none. Compare two only in one space.
- The reply has a mark: `full`; `degraded` (a read or a model stage was not made: the reply names which and why);
  `abstained` (nothing bears on the question: no row is served, never an invented one);
  `skipped` (the reader's budget is `none`). Nothing found is an empty list with its reason.
- An ask runs by a plan. Each effort is one; hand in `plan` to have the question searched by yours instead. It is data:
  written out in the call it is kept nowhere, so you can try one, and save it when it answers better. This one finds rows
  by the question and by words of its own, walks three links from the five best, and serves ten:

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
    embedder makes of the words), `recall.arm.time` (in a window: the rows nearest now, or with `"take": "first"` the
    earliest of it), `recall.arm.walk` (its own word is `links`), `recall.arm.sources` (the rows the seeds were written
    from) and `recall.arm.ranked` (a whole search by an effort's own plan, as one list: its words are `effort` and
    `tokens`, the budget it is cut to). A leg may say its own `question`, `kinds`, `inside` (places), `seeds`, `window`,
    `rows` and `weight` (thousandths), and in `with` the words only its read understands; what it leaves out is the
    ask's, and it never looks wider than the ask. Two legs of one read in one round need names of their own (`named`).
  - `fields` narrows any leg, another pack's too: `{"speaker": "user"}` hands on only rows whose own field holds that very
    value; of several fields a row must hold every one, and a row without one of them is left out. A leg never answers one
    of its `seeds`: `recall.arm.time` with `"take": "first"` and `"rows": 1`, a row as the seed and the moment it was
    learned as the start of the window, answers the first row after it.
  - A leg may name the read of any other pack too, if that read is an ARM: it takes `recall.form.arm_asked` and answers
    `recall.form.arm_rows`, keys and scores and never a text; it may say of each row the span it found it by. It is asked
    as you: you must hold it, and so must every agent and pack between you and this one. Each key it hands in is read
    again as you, so a row you may not see is dropped, and nothing says so.
  - A process that has to think is a program: `{"Program": {"code": "..", "calls": [..], "values": {..}}}`, in
    JavaScript, and it only reads. `JSON.parse(input)` is the `question`, the `round`, `now_ms`, its `values` and the
    `rows` found so far: of each its number `n`, `kind`, `place`, `text`, `fields`, `occurred`, `learned`, and in `legs`
    its `rank` and `score` in every leg that found it, and the `span` it was found by where the leg says one. It ends by
    `finish(JSON.stringify({operations, next}))`, the two answers a fixed process gives:
    `{"Order": {"rows": [{"row": 3, "score": 1}]}}` puts rows in its order and leaves the others out, and
    `{"Again": {"gather": [..]}}` asks for legs of its own choosing. The reads it calls itself are named in `calls`
    (`await recall.arm.words({question: "mill"})`).
  - A program has so much fuel for a step and no more (the machine's `machine.code_guest.budget`). Where rows are long,
    say how much of each it is shown: `{"ProgramShown": {"characters": 800, "program": {"code": ".."}}}` shows it the
    row's fields and the first 800 characters of its text; `Program` shows it the whole text. You are served the rows
    whole all the same.
  - A program that weighs the rows against each other names what more it is shown, each thing once:
    `{"ProgramShownMore": {"characters": 800, "more": [{"name": "similarities", "rows": 40}, {"name": "links"}],
    "program": {"code": ".."}}}`. `characters` may be left out (the whole text). `rows` says of how many of the first
    rows it is told the thing (left out: of all it is shown). What it names stands in `JSON.parse(input)` beside the
    rest, under its name, and tells of the rows it is shown and of no other:
    - `similarities` is `{unit, rows, question, pairs, without_vector}`. A cosine is a whole number here: times `unit`,
      0.0001, it is the cosine. `rows` are the numbers `n` of the rows that have a vector and `without_vector` those of
      the others; `pairs[a][b - a - 1]` is of `rows[a]` and `rows[b]`, for `a` before `b`, and `question[a]` of the
      question and `rows[a]`. Where the ask has no vector `question` is null, and so is the number of two vectors that
      are not said to lie in one space.
    - `vectors` is `{question, rows}`: the question's `{vector, space}`, and `{n, vector, space}` of each row, both null
      where it has none. 1,024 numbers are some 12 KB, and the input of a program ends at 1 MiB: say `rows`.
    - `links` is `{n, subject, supersedes, written_from}` of each row. `subject` is a number of this input alone: claims
      with the same one are about the same thing. The others are numbers `n`. A link to a row the program is not shown is
      left out, and nothing says so.

    The question's vector is the one you hand in, else the one the vault's own embedder makes of its words.
  - A SPAN is a part of a row's text: `{"from": 12, "to": 40}`, in bytes of that text in UTF-8, counted from 0, `from` the
    first byte of the part and `to` the first after it. An order may say which part of a row to serve
    (`{"row": 3, "score": 1, "span": {"from": 12, "to": 40}}`); where it says none, the part an arm found the row by
    stands, and where nobody said one the row is served as ever. You are served exactly that part, as a `Passage` whose
    reference opens the whole, and only its tokens are counted. A JavaScript string counts in UTF-16 units and not in
    bytes, so a program makes a span like this:

```js
// How many bytes a string is in UTF-8.
const bytes = (text) => [...text].reduce((n, letter) => {
  const code = letter.codePointAt(0);
  return n + (code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4);
}, 0);
// The span of `part`, which the text holds.
const spanOf = (text, part) => {
  const from = bytes(text.slice(0, text.indexOf(part)));
  return { from, to: from + bytes(part) };
};
```

  - The operations: `"Floors"`, `{"NearestNow": {"both_clocks": false}}`, `{"Blend": {}}`, `{"Rerank": {"rows": 30}}`,
    `{"Order": {"rows": [..]}}`, `{"Cut": {"rows": 10}}`, `{"Pack": {"tokens": 2000}}`, `"ByTime"`. A number you say in the
    call wins over the plan's, the plan's over the vault's; none passes the reader's budget. A spread over time you ask
    for is made before the last cut.
  - The reply's `plan` names it and says how many rows each leg found. A plan that does not hold together is refused
    `recall.plan_unfit` with the round and the reason, and nothing is read.
  - What did not run is named under `not_run` with its word, and the reply is then `degraded`. A leg is left out: you, or
    one between you and this pack, may not ask that read (`grant.missing_power`), the verb is no read
    (`gate.read_wrote`), or no such arm stands here (`recall.step_not_run`). For a program the effort's own plan answers
    the whole ask: it was refused (`grant.missing_power`: a program runs through Code Mode's `codemode.view`, as you and
    as every one between), it failed (`machine.code_guest.budget`: out of fuel), or it ended by no decision that holds
    together (`recall.step_not_run`, `recall.plan_unfit`). `recall.span_unfit` names a leg, or the `process`, that did run
    and said a span which is no part of its row's text (empty, reversed, past the end, or cutting a character): that row
    is served as if nobody had said one, whole or as its passage.
  - An update of a pack that asks for one more power waits for the Owner's yes, as every such update does. While a pack
    between you and this one does not hold `codemode.view`, the effort's own plan answers and the reply says so.
  - Left out, by name, while the form keeps their places: weights learned from use (`Blend`), a learned choice of the next
    read (`next`), the rerank (`Rerank`), a second question written by a model (a leg's `question`).
- To find a string to the letter (a path, a name, a phrase with its signs), quote it in the question and hand in the plan
  that is shipped for it: `{"Shipped": {"name": "exact"}}`. Of the rows the words, the vector and the window find, those
  whose text holds what you quoted (`"..."`, backticks, `「...」`; the whole question where you quote nothing), exactly
  and in order, come first, the newest before the others, and the rest below them. Where no row holds it the effort's
  own plan answers as ever, and `not_run` says `recall.no_exact_hit`.
- Each arm is a read of its own too, with a power of its own: `recall.arm.words` and the five others, asked by
  themselves, answer the keys and scores a leg would be given.
- `recall.plan.save` keeps a plan at the place of the call. `id` is null for a new plan, or a plan's id for another
  version of it; no version is ever changed. It answers the plan's id, the version's id and number, the record that holds
  it, and what an ask by it costs (reads, programs, model calls).
  - Ask by it with `plan`: `{"Saved": {"plan": "<id>", "version": null}}`. A plan's id is its newest version, a version's
    id is exactly that one. An id that names no plan you are given is refused `recall.no_such_plan`.
  - To have everybody who asks at a place answered by it, set `recall.effort.plans` there: a map from an effort to
    `<plan id>` (its newest version) or `<plan id>/<version id>` (that one). Take the entry out, and the effort answers
    as it did before.
  - Each reply names the plan and the version that made it (`plan`, `plan_version`). Where the asker may not read the plan
    the Setting names, or it is erased, the effort's own plan answers: the reply is `degraded` and `not_run` says why.
  - It runs as whoever asks: what its programs and the reads of other packs in it need, the asker must hold.
  - `recall.plan.get` reads the plans kept here (`"Here"`), one of them (`{"Saved": {"plan": "<id>", "version": null}}`),
    or the one an effort ships with, to start from (`{"Effort": "medium"}`): each with its cost, and who saved it when.
- To know which of two versions of a plan answers better, keep questions with the rows that answer them and let both
  answer all of them. `recall.question.put` keeps a `question` with the keys of the `rows` that bear on it, as a reply
  names them, and answers the record that holds it. A kept question is served by no ask, is shown to nobody who may not
  read all its rows, and goes when one of them goes. The pack `experiment` then asks both versions and writes one
  verdict:
  - `experiment.open` takes the filler `recall`; as the `thing`, the record (`row`) of the plan's first version; as the
    `incumbent`, the `hash` of the version to beat. `recall.plan.save` and `recall.plan.get` tell both. Its axis is
    `found`, `Primary`, from the `Run`: the share of the question's rows that the version served. `speed` is an axis
    too; a goal that names it accepts that a clock is read.
  - The kept questions are the cases (`experiment.cases.author`), and the `change` of `experiment.fork` is the record
    of the other version.
  - Each version is asked a question as anybody asks it where it is kept, at effort `medium` for what the plan leaves
    out, and is handed its words alone: no plan and no program is told which rows were kept with it.
  - A version is not measured on a question where one of its steps did not run: the call is refused
    `recall.step_not_run`, which names the step and its word, and no verdict is written. The packs `experiment` and
    `recall` stand between you and the reads of the plan. Both hold `codemode.view`, so its programs run; another
    pack's read that a leg names, and each read that a program calls itself, the Owner must give to both
    (`grant.give`).
  - A verdict puts nothing in use. Name the version that won in `recall.effort.plans`, and the next ask is answered by
    it.
- `recall.step` is one step of your own loop: search, continue (the next rows), widen (twice the rows, or twice your
  budget where that is what cut them), drill (the rows a served row was written from), expand (the whole words of a row
  served as a passage), stop. Hand each step the handle the last one answered.
- Name the people the answer will be shown to in the frame's audience: rows they may not read are left out.
- Leave out `rows` and you get the best rows until your budget is full. Say a number to get no more than that (0 or
  more than 1,000 serve at most 1,000, and the reply says so). `txt`, `md` or `json` gives the rows as text. A search
  by time reads at most 8,192 rows of each table, in key order: in a window that holds more, the rows past them are
  dropped by key, not by nearness (the newest may be among them), and the reply names the ceiling. The reply is cut to
  the reader's budget in tokens (`reader_tokens`, else `recall.reader_budget`; 0 is no cut), which counts the words
  served, a passage's as a passage's; a row past it is named in `cut`, and a `continue` offers it again in its rank
  order, unless nothing of the row fits the whole budget (then it is passed over). A reply whose every row the budget
  cut is `degraded`, empty for `filter_matched_none` with a hint to raise the budget. When the vault's budget is
  `none`, no number of yours searches.
- An entity is served by its label; its document is a read of its own.
- A claim the vault replaced, withdrew or has not approved is never served: it is named in `cut` with its reason, and
  `replaced_by`, in the order of `cut`, holds the key of the claim that replaced it. A claim whose body does not decode is
  not served either, and is named nowhere.
- A message found by its words comes back as its turn.
- `recall.floor` holds the floors a vector score is judged by, in hundredths: 30 is a cosine of 0.30. What a score is
  worth differs from one embedder to the next. With no applicable Setting or calibration nothing is withheld for its
  score. The Setting ships empty.
  - An entry holds one pair and nothing else, `{"weak": <0..=100>, "strong": <0..=100>}` with `weak <= strong`. Its key
    is `<space_hex>/<kind>` (one kind of row), `<space_hex>` (every kind in it) or `default`. Searches take the kind
    entry first, then the space entry, then the space's calibration, then `default`. `memory.vector_status` names the
    space of the vault's own embedder.
  - `recall.floor.calibrate` keeps one pair per `space`. Send the same space in `binding`, with `model_id`,
    `question_prefix`, `document_prefix` and optional `fast_dims`. Send `query_vectors` and `doc_vectors` in
    `ADMISSION_PROBE_PAIRS` order. Inverted or collapsed scores leave the old pair untouched. If probing is skipped,
    send only `model_default` (weak and strong in hundredths) beside the space and binding. This fallback never
    replaces an actual measurement of the same binding. The reply gives the source, floors and any probe statistics.
  - When the binding changes, calibrate again. On `recall.arm.vector` a plan can supply the active binding fingerprint
    (`ProbeBindingKey::fingerprint()` in hex) in `with.binding`. `recall.ask` and `recall.step` ignore a calibration
    that does not match it.
  - Where a pair is set, a row that only the vector found is withheld under `weak` and counted in `withheld_by_floor`.
    The reply abstains where no word hits and every score lies under `weak`, and where the scores are all alike and none
    reaches `strong`.
  - While an entry has any other shape, `recall.ask` and every search of `recall.step` are refused
    `recall.input_refused` and name it. Mend it with `setting.set`, which replaces the whole map.
- With `recall.capture.runs` on (off by default until run rows are pruned), each ask that is not skipped names its
  `run`, and the machine that ranked keeps one run row for it (which act, and when; no word of the question or of a
  row). A run may have no row: the core can land an ask without its later work. A `deadline_ms` cuts the plan by the time the ask has spent: the reply is then
  `partial` and says so.

## Compose reads over keys you already have

These four reads need no plan, handle, embedder or saved run. Each checks your read access again. A key you cannot
read is treated exactly like a missing key. Send up to 512 entries per call (the first 512 are considered; the whole
input must fit in 256 KiB). For the first three reads a candidate is `{key, score_ppm}`: a prior in parts per million,
zero by default. The first occurrence of a key wins. `limit` defaults to 20, at most 256; zero returns no items.
The reply has `items` (`key`, `score_ppm`, `why`) and `dropped_unreadable`, counting only missing or unreadable inputs.
Pass the keys and scores to the next read, or just the keys to expand.

- `recall.op.diffuse`: send `seeds`. Adds heat along outgoing entity links for `steps` (default 2, clamped to 1–6),
  keeping the seeds and the intermediate results. `damping_milli` (default 850, at most 1000) is the fraction in
  thousandths that travels each step. Only readable links to readable entities share that heat.
- `recall.op.rerank`: send `query` and `candidates`. Matches on more query terms and the exact phrase come first;
  the prior contributes a tenth of the score. Both this and diffusion break equal scores by key.
- `recall.op.diversify`: send `candidates`. Each selection balances the prior against the largest word-set overlap
  with a previous selection. `lambda_milli` weights relevance (default 700, 1000 for relevance alone). Ties keep
  input order. The returned scores are the priors, not the selection order.
- `recall.op.expand`: send `keys` in the order to read them. Each item has `key`, `text` and `neighbors`. With
  `include_neighbors: true`, these are one-hop `[key, short label]` pairs. `max_tokens` (default and ceiling 65,536)
  pays for both text and labels in o200k_base tokens. `total_tokens` reports what was served. Expansion stops before
  the first text or label that does not fit and sets `truncated`, also set at a key, text or turn size ceiling.

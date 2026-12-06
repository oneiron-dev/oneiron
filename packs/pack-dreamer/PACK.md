# The dreamer pack

The vault's standing, unprompted work. The pack has a compiled body with ONE verb that runs:

- `dreamer.pass`: a person (the Owner, or whoever a Grant names) hands it the keys of rows; it reads them through the
  caller's own view, asks the Dreamer's model through model-routing (`model.bind`, then `model.generate.unkept`) and
  writes ONE `dreamer.note` whose lines are the model's answer and whose sources are every row it read. A long pass is
  read in pages (at most `dreamer.pass.rows_max` rows and `dreamer.pass.bytes_max` bytes of text in one page): each
  page is a pass of its own with its own note, and the pass then writes one note from all of them. No length of a pass
  is refused. Its answer names the note and how many rows it was written from.

It brings as well

- three kinds of row, all Memory's and all derived from the rows they name: `dreamer.note` (what a pass or a wake
  did, in plain lines), `dreamer.finding` (one thing found for a reader) and `dreamer.suggestion` (a proposal that
  names an act and starts none);
- the keys a wake and a pass read, every one a plan that refuses no work;
- one switch, `dreamer.model`, that selects the position the Dreamer's model stands in, and the file
  `model/positions.md` with one line for each position;
- the Dreamer's definition (`agents/dreamer/AGENT.md`), nine recipes under `recipes/`, two programs under `programs/`
  and the pass's instruction (`programs/pass.md`): each tells the Dreamer, step by step, what one kind of wake does.
  The scheduled wakes wait for the core's needs named in `NOTES.md`; the pass runs today.

The Dreamer deletes nothing, erases nothing and sends nothing: the strongest act a file names is an archive, which
comes back by the core's restore, and a message is a draft that waits for the owner.

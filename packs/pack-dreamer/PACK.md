# The dreamer pack

The vault's standing, unprompted work. The pack has a compiled body with TWO verbs:

- `dreamer.pass`: a person (the Owner, or whoever a Grant names) or the Dreamer hands it the keys of rows; it reads them
  through the caller's own view, asks the Dreamer's model through model-routing (`model.bind`, then
  `model.generate.unkept`) and writes ONE `dreamer.note` whose lines are the model's answer and whose sources are every
  row it read. A long pass is read in pages (at most `dreamer.pass.rows_max` rows and `dreamer.pass.bytes_max` bytes of
  text in one page): each page is a pass of its own with its own note, and the pass then writes one note from all of
  them. No length of a pass is refused. Its answer names the note and how many rows it was written from.
- `dreamer.admit`: the Owner takes the Dreamer onto the vault's roster, with the definition and the Grant this
  declaration pins, and the row of each recipe a wake hands on is written. Called again, it changes nothing.

Where the words of a pass may go is decided before anything is sent:

- The pass takes the highest level of all its rows. Above public, it goes only to a model proved to run on this machine
  (`model.offers`, each offer of the role; then a bind that no other offer can answer). Without that proof it is
  refused, `dreamer.route_not_proved`, and no model was called. A server on the loopback address counts as an outside
  party until the Owner attests it in `wire_chat.servers`, and again from the moment he takes that back.
- Public words go to the model the Owner bound to the role, here or in a cloud.
- A row at a place listed in `dreamer.refused_places` (ids in hex, or a beginning of one of eight digits or more, of a
  world or a project) is refused whatever its level, `dreamer.place_refused`. A list that cannot be read refuses all.

It brings as well

- three kinds of row, all Memory's and all derived from the rows they name: `dreamer.note` (what a pass or a wake
  did, in plain lines), `dreamer.finding` (one thing found for a reader) and `dreamer.suggestion` (a proposal that
  names an act and starts none); and `dreamer.recipe`, which names a recipe's file so that a wake can stand on it;
- the agent `dreamer.dreamer` and two jobs that wake it: `dreamer.continuous` (`dreamer.continuous.every`, half an
  hour) and `dreamer.suggest` (`dreamer.suggest.every`, a week). Both wait for `dreamer.wakes.on`, which ships off;
- the keys a wake and a pass read, every one a plan that refuses no work;
- one switch, `dreamer.model`, that selects the position the Dreamer's model stands in, and the file
  `model/positions.md` with one line for each position;
- the Dreamer's definition (`agents/dreamer/AGENT.md`), nine recipes under `recipes/`, two programs under `programs/`
  and the pass's instruction (`programs/pass.md`): each tells the Dreamer, step by step, what one kind of wake does.
  The wakes that wait for a verb nobody serves yet are named in `NOTES.md` and are not declared.

The Dreamer deletes nothing, erases nothing and sends nothing: the strongest act a file names is an archive, which
comes back by the core's restore, and a message is a draft that waits for the owner.

## Switching it on, and retiring the outside tick (`dreamer.retire_python_note`)

The Dreamer takes the place of a timer outside the vault that read notes through an open door with the Owner's key. In
this order, each step a person's:

1. Set `dreamer.refused_places` to the worlds and projects the Dreamer is kept out of: the places the tick refused by id.
2. Bind the role `dreamer.model.first` in `model.roles` to a model on this machine (attest its server in
   `wire_chat.servers` when it is one), and beside it a cloud's only if public words may go there.
3. Call `dreamer.admit`, name the agent on a machine (`machine.name_agent`) and enrol its seat's key
   (`people.enrol_key`).
4. Stop and disable the timer `oneiron-dreamer-lyber-deepseek.timer` and its service
   `oneiron-dreamer-lyber-deepseek.service`, which run `oneiron_dreamer_tick.py`. Two writers at once would settle the
   same notes twice.
5. Set `dreamer.wakes.on`, and see a wake in the Dreamer's inbox (`dispatch.inbox`) and its `dreamer.note` after it.
6. Stop and disable the relays that only the tick used: `oneiron-lyber-dreamer-relay.service` (127.0.0.1:18101) and
   `oneiron-ember-dreamer-relay.service`; then put the script away.

To go back: clear `dreamer.wakes.on`, and enable the relays, the service and the timer again. An upgrade that changes the
Dreamer's definition brings a new agent: call `dreamer.admit` again and repeat step 3; one that changes a recipe asks
for the call alone.

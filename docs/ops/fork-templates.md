# Start different members from Code Mode, and keep one

An agent that runs programs can start several members in one of them, each told something else, and save what one of
them was told as a definition of its own. There is no verb for a team: a member is one `dispatch.spawn`, which answers
with the id of its child once the start is written down.

## Who may

A program runs as you, under your Grant. A start that names no `definition` starts you once more with other
instructions, so you have to be a resident admitted from a definition (`docs/ops/definition-resident.md`). Its bound
holds, beside `codemode.execute` and `memory.read`:

- `dispatch.spawn`, `agentdef.get` and `agentdef.seat_of`, to start a member. `agentdef.get` is the power of
  `agentdef.list` and `agentdef.resolve` too;
- `agentdef.save`, to keep one;
- what a member needs for itself: it may do only what both you and the definition it is told from may.

## Read the forms first

`finish(await help("dispatch.spawn"))` gives the whole input of a verb you hold, the optional parts inside it too
(`one_shot`, its `edits`, `narrowing`); so it is with `agentdef.list`, `agentdef.save` and `agentdef.resolve`. A verb
you do not hold is not in `help`, and its path is refused (`help.refused`).

## A program

For the tool `execute` (`docs/ops/attach.md`). It reads a note "Harbour brief" and a definition "Harbour critic" at your
place: put your own names there.

```js
// What every member reads: a note that stands here.
const [brief] = await notes.find({ words: "harbour brief", count: 1 });
const prompt = brief.note.key;
// An id of your own for each start: the note's, with the number of the member for its last two digits.
const own = prompt.key.map((byte) => byte.toString(16).padStart(2, "0")).join("");
const key = (member) => own.slice(0, -2) + String(member).padStart(2, "0");
const start = (member, told) => dispatch.spawn({ ...told, need: "harbour.review", prompt, id: key(member) });

// One member is told what a saved definition says, another your own instructions and a line more.
const usable = await agentdef.list({ usable: true });
const critic = usable.find(({ name }) => name === "Harbour critic");
const named = await start(1, { template: critic.name });
const line = { id: "tide", parent: null, key: "tide", labels: [], text: "Weigh every design at low tide." };
const edited = await start(2, { one_shot: { edits: [{ Add: line }] } });

// The second is worth keeping: save what it was started with under a name, and start one more by that name.
const name = "Low tide reviewer";
const [known] = await agentdef.list({ usable: true, words: name });
const kept = known ? known.newest : (await agentdef.save({ name, from_child: edited.child })).made;
const again = await start(3, { template: name });

const read = await agentdef.resolve({ Inspect: { version: kept } });
finish(JSON.stringify({
  named: named.child, edited: edited.child, again: again.child,
  kept: { name: read.fields.name, base: read.delta.base, from_child: read.from_child },
}));
```

## What a member is told

| the call has | the member is told |
|---|---|
| `one_shot` | your own instructions with a change, or those of the `base` it names (`definition` and `version`). `edits` add, replace and drop blocks by their ids, and blocks stand in the order of their `key`; instructions saved as one text are the one block `instructions`. `models`, `connectors`, `verbs` and `places` are whole lists: one left out stays as it was, an empty one is none. |
| `template` | the newest version of the definition of that name. `agentdef.list({ usable: true })` gives the names that can be taken here now: none that is switched off or retired. Where two definitions have one name it gives `@` and an id for each, and `template` takes that as it is. |
| `kind` alone | what the Owner's Setting `tasks.fork_template` names for that kind, or the same key among the dials of your own definition, else your own instructions. |
| none of these | the same: the kind is `solo` then. |

With a `definition` beside them the resident of that definition is started, not you, and neither the Setting nor the
dial is asked. A call with a `definition` and none of them is the start it always was.

`context` stands beside any of these and changes no instruction. It changes the view of the context board the member is
given: `said` gives fields of a block by its id (`{ aim: [{ Text: "Weigh the newest task first." }] }`), `deleted` names
fields that count as said by nobody, `placed` puts a block in and `removed` takes one out. A field it leaves unsaid is
what the definition the member is told from keeps (`agentdef.save({ definition, context })`), else what your own view
says, or with `pin` an exact version of a view. `board.frame.read` with `explain` tells a member who said each field of
a board that it kept.

## Keep one

`agentdef.save({ name, from_child })` keeps the change a member was started with, on the very version it was started on.
Until then it is a definition nowhere. Only who started the member may save it, and only a start with `one_shot` or
`context` has a change to save (`agentdef.no_recorded_change`). `agentdef.resolve` reads it back:
`{ Inspect: { version } }` a saved version, its base and the child it came from; `{ Run: { child } }` what a member was
started on.

## Once, not twice

`id` names a start. The same start under the same `id` is the member that is there, so a program that stopped half-way
is run again as it is. It is not resumed: a resumed program is handed no answer it had before, no child's id either.
Another start under that `id` is refused (`dispatch.spawn_conflict`). Without an `id` every call starts a new member.

Where the Owner is asked first, a start throws `Held`, and the program ends there unless it catches it. His yes starts
that member, once.

## What a member does today

It runs at the seat your own definition names, whatever it is told:

- `seatendpoint`: it sends one request to the endpoint your definition names: its instructions, then the key of the note
  and the need. `model.offers` and `model.attempt.free.unkept` stand in both bounds for this, and the Owner gives the
  pack `dispatch` the power `model.offers`. The answer does not come back yet: the run ends `dispatch.seat_unreadable`.
- `loop`, which runs a definition that names no seat: it asks no model yet. Its first try writes a row, and the Gate
  takes none from the seat of a started child (`gate.carry_answer_not_kept`).

So neither sends a member its view yet. What `context` changed is bound to the member all the same, and the board shows
it to every call the member makes.

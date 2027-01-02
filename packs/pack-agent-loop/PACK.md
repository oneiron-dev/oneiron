# loop

Our own agent's seat. One try of one run: the seat builds what the model reads (the context board's frame and the
run's kept steps, cut by the fold's window), calls a model, keeps the reply, heals its wrapping onto the bare wire,
runs the reply's program call by call through the Gate as the agent, posts what was said, and rests or parks.

Send the program bare, with no fences and no tags. Use `finish(text)` to return output to the next step.
To rest, send `rest()` on its own line followed by any speech for the room. A console block written by the
model is thrown away; only the sandbox writes the console.

Granted verbs are dotted async functions: `await verb.name(args)`. `await help()` lists them, `await help("branch")`
one branch, `await help("verb.name")` gives a signature, `await help({ search: "words" })` searches.
Answers use short model IDs (`no1`, `pr1`), valid as inputs.

Each step is kept as `loop.step` (opened before its request leaves, closed with the reply) and read with `loop.steps`.

An edit request on a note wakes a run of its own. The new turn shows the instruction, the passage and a little of the text
around it, and it is settled once: `rest()`, and on the next line one JSON object, `{"apply": "..."}` or `{"suggest": "..."}` by the
request's mode, or `{"answer": "..."}`. A program of such a run only reads the note; its `input` is JSON with the
`request` and the `note`. What is said reaches no room.

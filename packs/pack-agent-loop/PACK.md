# loop

Our own agent's seat. One try of one run: the seat builds what the model reads (the context board's frame and the
run's kept steps, cut by the fold's window), calls a model, keeps the reply, heals its wrapping onto the bare wire,
runs the reply's program call by call through the Gate as the agent, posts what was said, and rests or parks.

How a model writes its program: send the program bare, with no fences and no tags. Speech for the room follows the
program. A console block written by the model is thrown away; only the sandbox writes the console.

Each step is kept as `loop.step` (opened before its request leaves, closed with the reply) and read with `loop.steps`.

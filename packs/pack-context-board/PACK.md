# The context board

The context board builds what an agent sees of the vault's present state before a model call: typed lines in
sections (worlds, memories, tasks, the room, skills, what changed), under one budget, and it keeps a record of that
frame. Every row's text in a frame is data inside a fence: it names no section, closes no fence and gives no order.

- `board.frame.build` builds the frame of a step and keeps it; `board.frame.peek` builds it and keeps nothing.
- `board.frame.read` reads a kept frame again through today's view; `board.expand` gives one line in full.
- `board.layout.set` stages your own layout (shares, folds, filters) for the next turn.
- `board.pin.put` and `board.pin.drop` hold a row you may already read on your board.

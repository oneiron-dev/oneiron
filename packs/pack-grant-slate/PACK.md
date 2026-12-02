# The Grant slate (`slate`)

An actor arrives with a description of itself: a tool server with its tools, a foreign agent with its card, a pack
with the powers it asks, one of our own agents with its charter. This pack drafts the rows that bound it, one row for
each thing it can do, and keeps them as one slate for one yes. A draft grants nothing.

Modes, each stricter than the one before: always allow (never ask), ask when unsure, always ask, never allow. A row
with no mode keeps the mode of its class.

After a drift (`slate.diff`) only a wider row asks again; a row that is the same or narrower carries; a removed row
drops. A diff is made against the actor's newest accepted slate (any other base: `slate.not_newest`), and a newer
draft or diff discards its own drafter's older draft of that actor; the accept of one slate discards the others. An accept that names a description or rows other than the slate's is
refused `slate.hash_differs`; nobody accepts a slate that bounds them, or one they proposed as an agent or a pack.

A charter is compiled into a proposal (its text and rows) that waits beside the rows in force and changes none of
them; the charter's document is the text last stamped. The yes on the agent's slate, drafted or in force, stamps the
proposal only when it names the charter's id and both hashes as they were reviewed; on the slate in force that slate
stands as it is. `slate.discard` with a charter's id declines the proposal. Rows are in force only while the
document still reads the stamped text.

## The grammar of a charter
One rule a line; blank lines and lines starting with `#` are skipped.
- `never <verb>` or `never <verb> on <channel>` (a verb is `*` or `a-z`, `0-9`, `_`)
- `cap <n> sends per <day|week|month|<m>s> on <channel>`
- `cap spend <n> <unit> per <day|week|month> on <channel>`
- `rate <n> per <m>s on <channel>`
A number is a whole number from 1; a cap's channel is never `*`. One line outside the grammar refuses the whole text.

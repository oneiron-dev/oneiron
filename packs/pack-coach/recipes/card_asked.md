# Recipe `card_asked`: a health card that asks the Coach

Woken by `agent-health` when a person asks on a card (`health.card.ask` names the drafter, `coach` by default). From
old `crates/oneiron-server/src/ai_host/coach_health.rs`.

## Steps
1. Read the card (`health.card.get`), the skills its run loaded with their instructions (`skills.get`) and the
   agent's task (`tasks.get`), ALL WHOLE: their sizes are measured, never cut.
2. Draft ONE proposal: either the whole new instructions of ONE loaded skill (filed with `skills.fork` as a
   candidate of exactly the revision the run loaded), or a prompt to inject before a fork-resume (data, filed as
   the card's answer with `heal.observe`).
3. The draft names the rows it was read from, each by the verb of step 1 that read it (`health.card.get`,
   `skills.get`, `tasks.get`; FIX 6997). Nothing is edited or resumed here; a person settles the card.

## Cases (each a rule of the old file, kept)
1. One proposal per ask; the revision is the one the card's run loaded, bound by the engine, never chosen by you.
2. The answer is one JSON object; none, and you file nothing and say so in your note.
3. The Coach pays, on one line per ask.

# discovery

How an owner states what he assumes about a business, tests it with evidence and comes to a call: fit, pivot or
kill. The call is always a person's; this pack proposes and never decides.

## What it holds
- `discovery.assumption`: a claim on a project. Its predicate is its state (`discovery.assumption.untested`,
  `.supported`, `.refuted`), its value the statement in one sentence, its stake how much rests on it (critical or
  ordinary), its sources the evidence rows. A change of state is a newer claim beside the old one.
- `discovery.call`: a claim on a project. Its predicate is the call (`discovery.call.fit`, `.pivot`, `.kill`), its
  value the reason in one line, its sources the assumptions it rests on. Written by a person.

Erase an evidence row and the assumptions that rested on it go with it. Erase the project and every assumption and
call on it goes.

## Skills
- `map-the-assumptions`: list what must be true, one testable sentence each, critical and least known first.
- `grade-the-evidence`: weigh the evidence for one assumption and propose its state, citing every row used.
- `design-a-test`: the smallest test that could prove one assumption wrong, with its pass line written first.
- `prepare-the-call`: one brief for the person who makes the call; the skill writes no call.
- `market-watch`: read the watch's sources for one market and keep what changed as notes.

## The agent
`market-watcher` runs `market-watch` for the person who armed the watch, on that person's line. It needs the
powers `web.search`, `web.fetch` and `web.keep` (the verbs of `web-access`) and `notes.create` (the notes pack's
verb); the pack cannot ask for them yet (the owner gives them by hand).

## The watch
`discovery.watch`, armed by a person once per market with its own cadence, wakes the market watcher through
`dispatch.wake` when due. Not active yet: it waits for the core to run a job of a pack with no body.

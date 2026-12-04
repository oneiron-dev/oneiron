# ads

Words, skills and three kinds of row for making ads, having them reviewed, and learning from their measured results
which to make next.

This pack has no code. It writes nothing, runs nothing, publishes nothing and spends nothing. Running an ad and
spending on a platform is a verb of that platform's connector pack, under a Grant and a hold on a line; the cap of
spend is the cap of that line. A person approves each creative before it runs: that is the mode of the connector's
publish verb at Check-in, which the owner can change.

## Its skills
- `ads-brief-to-variants`: from one brief, write several variants of a creative, each a file and a draft.
- `ads-hooks`: write the opening lines a creative starts with.
- `ads-page-copy`: write the page a creative sends people to.
- `ads-review`: review a draft creative before a person approves it.
- `ads-comparison`: compare the results of creatives under the four rules of measuring.

## Its other files
- `rules/measuring.md`: the four rules of measuring, each a default with its reason.
- `definitions/kinds.md`: the three kinds, every field, and who writes each.

## Its kinds
- `ads.creative`: a claim on an artifact of the `artifacts` pack: its state, the platform it is for, the brief it
  came from and its hook. A move of state is a newer claim; the first is never changed.
- `ads.result`: a record of one creative's numbers on one platform for one day, with the five definitions they were
  counted under. A platform's connector is meant to write it, but nothing guards that today: anyone who may write
  Memory at the place can put one. The comparison leaves out a result whose stored writer is `Human` or `Agent`;
  among the others today's store cannot tell the platform's connector from another pack or a machine: that guard is
  the core's writer admission for a kind (G139), and until it lands a result is believed no further than its
  writer's class goes.
- `ads.reference`: a record of a public ad kept as an example: its address and a kept picture, and no number.

## What an agent that uses the skills needs
This pack asks for no power itself. An agent that runs its skills needs, at the place of the work, from the owner:
the write of `artifacts` (`artifacts.upload`) for each variant's file, the read of `artifacts` (`artifacts.read`,
`artifacts.versions`), and `memory.read` to be shown what it reads. Writing an `ads.creative` claim waits for the
core's writer of a bodyless pack's rows (NOTES.md, "Not done").

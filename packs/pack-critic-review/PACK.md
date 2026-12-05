# critic

A review of one piece of finished work by several critics.

- `critic.review.run` starts one critic for each definition you name, at the place of the reviewed row, under a
  maximum you quote; each critic reads and proposes, and adds what it finds with `critic.finding.add`.
- `critic.triage.make` joins the findings that name the same flaw at the same place, ranks what is left and says
  accept, revise or discard, with the weight it used for each critic and where that weight came from.
- `critic.outcome.record` says what became of the work, with its anchor: the Owner's verdict, a held-out run, an
  audit or an outcome in the world. Agreement among critics is no anchor.
- `critic.get` and `critic.list` read reviews, their findings, triages and outcomes.

A verdict "discard" removes nothing: the reviewed row stays as it was.

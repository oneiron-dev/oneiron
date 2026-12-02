# heal: self-healing

The record of what went wrong in the vault's own working, and the link from each repair to what it mends.

- A diagnostic (`heal.observe`) is one typed observation: a detector, a class from the pack's closed list, the actor,
  the source, expected and actual values, a replay hash and ids. It holds no text. The same finding filed twice is one
  row. A finding an agent files lands as tier 2 or 3, never as tier 1: tier 1 is written only by the pack's own job
  `heal.detect`. An agent's finding is proposed until someone else closes or labels it.
- A case (`heal.case.get`) is one failed try: the pack opens it itself when a task's try ends failed. A diagnoser
  records the cause (`heal.case.note`), hands it to a person (`heal.case.hand`) or closes it.
- An issue (`heal.report`, `heal.report_blocked`) is a filed problem with a note. Anyone may file one, a guest too; the
  reporter withdraws it. Filing an issue fails no task and sends nothing.
- A repair (`heal.repair.link`) is a link: this act or proposal mends this case, issue or diagnostic. The act that
  mends is always a verb of the pack that owns the mended thing. Whoever proposed a repair does not settle it.
- The pack changes no task, no try and no receipt. It erases and rewrites nothing; a diagnostic is closed by a later
  row.

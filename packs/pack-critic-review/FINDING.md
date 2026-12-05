# How a critic writes a finding

Call `critic.finding.add` once for each flaw you find, inside your own run, with:

- `review`: the review you were started for;
- `flaw`: its kind (lowercase letters, digits and underscores, starting with a letter: `off_by_one`, `missing_test`;
  never a severity, a lens or a model's name) and where it sits: the whole work, or a byte range of its text;
- `verdict` (accept, revise or discard), `severity` (info, low, medium, high, blocking), `confidence` per mille;
- `text`: what is wrong, in plain sentences; `evidence`: references, not quotes; `suggested_edit` when you have one.

You propose; you change nothing else. Two critics who name the same flaw at the same place are one finding.

# correction: the record of corrections

One record for each piece of an agent's work that a person settled: let stand untouched, changed, or rejected. For
changed work the record holds the refs of the proposed and the final version, the way the change was measured, its
size and the counts of what was added, removed, kept and moved. It holds no text of either version. It blames nobody.

- `correction.capture`: the pack that holds the draft calls it when a settlement lands. It takes the settlement's row,
  the two refs and who drafted the work; it measures. A caller never hands in a size.
- `correction.void`: a later record voids one (a wrong pair of refs); the first stays.
- `correction.read`, `correction.list`: records the caller may read (a reader must be able to read both versions).
- `correction.tally`: for a subject inside one type of task, three counts and the mean size; no text.
- `correction.streak`: how many in a row stood untouched for an agent, a class of act and a place, and how sure that is.
  It writes nothing and asks nothing: a clean record gives nothing.
- `correction.pairs`: the proposed and the final bodies of changed work the caller may read.

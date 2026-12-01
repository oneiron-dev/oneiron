# correction: the record of corrections

One record for each piece of an agent's work that a person settled: let stand untouched, changed, or rejected. For
changed work the record holds the refs of the proposed and the final version, the way the change was measured, its
size and the counts of what was added, removed, kept and moved. It holds no text of either version. It blames nobody.

- `correction.capture`: the pack that holds the draft calls it when a settlement lands, with the settlement's row and
  the two refs. The pack reads from the settlement's row how the work was settled, who drafted it and what class of
  act it was: a caller says none of that, and never hands in a size. A row that is no settlement is refused
  (`correction.no_such_settlement`). Today the only settlement is a settled ask of Check-in, which a pack cannot read
  yet: such a capture is refused with `correction.settlement_not_readable` and no record is written.
- `correction.void`: a later record voids one (a wrong pair of refs); the first stays. A capture of the same settlement
  after the void writes its new standing record: that is the way back.
- `correction.read`, `correction.list`: records the caller may read (a reader must be able to read both versions).
- `correction.tally`: for a subject inside one type of task, three counts and the mean size of the records measured
  with the weight in force (absent when there is none), and how many it left out; numbers and ids, no text.
- `correction.streak`: how many in a row stood untouched for an agent, a class of act and a place, and how sure that is.
  It writes nothing and asks nothing: a clean record gives nothing.
- `correction.pairs`: one page of the proposed and the final bodies of changed work the caller may read, in the order
  of the records' ids; `next` is the cursor of the following page (`after`). A pair with an end the caller cannot read
  is left out and counted under the word its read ended in; an end whose read is held (it waits for an answer of a
  person) is counted under `correction.end_held`, and that read may have opened an ask.

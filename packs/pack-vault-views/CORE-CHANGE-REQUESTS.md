# Needs of the core (pack vault-views)

`id | the signature or behaviour you need | why, in ten words | which sentence it blocks`

Known by the brief's ids (not filed again): G15 (open asks with their place and run, proposals by run, readable by a
pack), G2 (the end of a try as a kind a pack can read), G10, G50 (a kind of the core's, NOTIFICATION, a pack may write),
G6, G66, G69, G117. Filed here:

VIEWS-N1 | an erase of a person reaches a pack's rows that name that person as their subject (a plain table keyed by the reader's id), or `ReaderRule::SubjectAndOwner` accepted at the install (BUDGET-N1) together with an erase that takes the subject's rows | a reader's marks must go when the reader is erased | 6 (erasing a reader removes that reader's marks)
VIEWS-N2 | a read of the core's log of reads of a sealed row (who read it, when, the reason stated), narrowed to those who may read that log | the board's "who read a sealed row" section reads the core's log | none of the gate (old `context_board/readers.rs`, not built)
VIEWS-N3 | `put_table_row` may name a row of a pack's own table (with a reader rule) as a source (`memory.source_not_memory` refuses every source outside Memory today) | items about a producer's own rows; marks going with their item | none of the gate; but an activity item can be about a row of Memory's only, so a producer whose event is about a row of its own table (a takeover ask, an outbox copy) cannot add an item about it; a mark names its item's row instead, and a plain delete of the item alone leaves its marks (ids only)

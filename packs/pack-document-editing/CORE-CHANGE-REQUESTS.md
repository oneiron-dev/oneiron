# Needs of the core, filed by the pack `documents`

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

- DOCED-KIND | the text calls (`MemoryCalls::edit`, `fork_at`, `import`) reach an entity of ANOTHER pack's kind from this pack's body: either the call takes the entity and the core reads its kind's declaration from the register, or a declared power lets a body write the text of an entity it does not own; today a body must hand in a `KindDecl`, and this body can only make one up from the row's kind name (no `indexed`, no `erased_with`) | a body cannot name another pack's kind declaration truthfully | 6.1, 6.2, 6.3, 6.8, 6.9
- DOCED-FORK-TEXT | an `edit` on a fork that the SAME batch opens (as `put_table_row_in_batch` reads a source the batch puts), or a `fork_at` that takes the fork's first change; today Memory's own door answers `memory.not_shown` ("no such version of this document is given to this reader") | a declared rewrite is a fork with its text, one act | 6.3 (its first clause), 6.8 (its last clause)
- DOCED-CURSOR | the place of a `TextCursor` whose character was deleted since: `DocumentRead::offset` answers `None` for it, while the cursor's own page says it "stands where it stood among the characters that remain"; one call that gives that place at a version | an insert after an anchor whose last character went detaches | 6.1 (an insert after an edited anchor; the sentence's three clauses hold without it)
- DOCED-WRITER | for a version of a line, the writer of each operation and the rows it names as sources, given only where the reader is shown them (today `read_at` "can NOT reach the writer or the sources of an operation") | a fork against the head names who wrote each change | none by number; the brief's row "Recorded edits of a proposal's text" (`change_attribution`, `earliest_opening` and `receipt_admission` have no caller until then)

Known by their ids and not filed again (the sentences they block are in `NOTES.md`):
- G37-DOOR: the Gate's door to the text layer. Through a body today `read_at` answers nothing and `edit`, `fork_at`
  and `import` are the contract's defaults, which answer `memory.move_not_made`.
- G45: one accept is one commit. This body already answers ONE batch for an accept (the import, the head move's
  row, the fork's row); the sentence is proved when the door is joined.
- The document policy of the core wave's plan: a caller with no power over the head is refused
  (`grant.missing_power`), never held and never turned into a fork.

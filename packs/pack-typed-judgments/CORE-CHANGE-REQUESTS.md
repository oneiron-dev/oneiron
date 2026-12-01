# Needs of the core (pack `typed-judgments`)

One need is filed here (JUDGE-N1). Every other need this pack met is listed by its id in the pack's brief (section 5),
and a listed need is not filed again. The sentences they block are in `NOTES.md` ("The gate").

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

- JUDGE-N1 | a body's view (`View::scan`, `View::get`, `MemoryCalls::read_rows`) gives a row of ANOTHER pack's plain table whose kind declares a reader rule (`ReaderRule::AnyoneInThePlace`), where the act's readers may read the row's place; and a job at the vault's level may then write at the place of such a row. Today the narrowed view gives a pack's body a plain-table row only when that pack owns the row's kind, whatever the reader rule (`core-gate-read`, the view's rule for a pack's body) | the fit job reads the labels another pack keeps | sentences 5, 6 and 7, and three of the four every pack owes (close, reopen and tick; the second reader; the erase). The same root as the heard feed that tells no row of another pack's plain table (C-2).

- G1 (ROUTE-G1): no entry of a body is called as the filler of the core's port `checkin.sure_model`; today the port is
  a host trait of `core-checkin`, and its question and answer (`TypedQuestion`, `TypedAnswer`) are not named by
  `core-pack-api`, so a pack can neither fill it nor spell its forms without a twin. Blocks sentences 1 to 4, 6, 8, 9.
- G9 (JUDGE-G1): no `checkin.decide` a pack can call, and the port's answer cannot carry the rung and the model.
  Blocks sentences 1 to 4, 6, 8, 9.
- G176 (JUDGE-G5): the context carries no deadline; the walk's clock (`walk::Clock`) has nothing to read. Blocks 2.
- G15 (JUDGE-G3): a pack cannot read the Gate's receipts: the raw chance, route and model of a past answer. Blocks 5 to 7.
- G2 (TAG-G1): not leaned on; the job reads the label rows at its cadence.
- G10 (TAG-G2): not met; the job's verb is reversible work with an undo `Unstated` and goes with no ask.
- MARK: built in the core since the brief (`KeyDecl::risky`, `SetBy`); every key here is NORMAL.

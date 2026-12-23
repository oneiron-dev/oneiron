# core-line: notes of the builder (notion 13, Line)

check after a warm one-line edit: 0.20 s | tests: 0.68 s | lines of Rust: 2,930 (the mail wave, run j2-join-2: one test of a hold taken again on a line of another place; measured on the builders' host)

## The mail wave, run j2-join-2 (1 Dec 2026)

- **A hold's row moves with its hold.** The hold's key names the hold alone (`rows.rs`, `hold_key`) and the row carries the place of the line it is held on, so a given-back hold taken again on a line of another place is the same one row, written at that place: nothing of it stays at the first place. Proved with lines at two places by `tests::hold_again::a_given_back_hold_taken_again_on_a_line_of_another_place_moves_its_one_row_to_that_place` (the row's place before, after the give-back and after the second take; both lines' counts). The Gate's receipt names such a row by one line at its new place (core-gate `commit/receipt.rs`, `TRIAL[gate-t8-move]`).

## The mail wave, run p3-line-4 (1 Dec 2026)

The fourth run of the paid job's hold, after the second reading of run p3-line-3.

- **The hold's row is a stored form** (`rows.rs`): written by name with `Draft::in_form` and read by the one strict
  reader through one function, `hold_row_of`. `take` carries a default and is left out of the bytes when it is 0, so
  a first take's bytes are those of a row with no such field; a field added from here on is added the same way.
- **A hold that was given back binds nothing** (`hold.rs`, `hold_within`; CHOICE C75): the act takes its hold again
  on the line and at the amount asked now, whatever the given-back hold named. While the hold stands, another line or
  amount is refused as before (LN-6). So a paid occurrence whose price Setting changed between two tries runs at the
  new price (core-gate `tick/paid_line_of_place.rs` proves it through the Gate).
- In the tick (core-gate `tick/due.rs`, `refuse_row`): a Schedule's row refused as the Grant's loss gives back, in
  the same commit, a hold of its act that an earlier tick left held, unless the act has an intent (LN-5).

## The mail wave, run p3-line-3 (1 Dec 2026)

The third run of the paid job's hold, after the second reading of run p3-line-2.

- **The table says the move** (`hold.rs`, `HOLD_LIFE`): an eighth row, "given back, hold, held". A given-back hold is
  no longer an end: the same act run again takes its hold again under the same id (CHOICE C75, the one reading).
- **The hold row counts its takes** (`rows.rs`, `HoldRow::take`: 0 for the first, one more at each take after a
  give-back) and **a give-back names the take it gives back** (`hold.rs`, `give_back_take`): repeated for an earlier
  take it writes nothing and leaves the later take as it is. `give_back` gives back the take its view shows.
- **A second take is the hold it was** while the hold stands: on another line or for another amount it is refused
  `line.act_has_a_hold` (LN-6); the cap is checked as it stands at the second take. (After a give-back the hold
  binds nothing: run p3-line-4 above.)
- In the tick (core-gate `tick/due.rs`) the give-back after a claim is out and the give-back of a firing refused
  before the door's hold step is in; see core-gate's notes, P3-11 to P3-15. This replaces the third point of run
  p3-line-2 below.

| id | kind | weight | one line |
|---|---|---|---|
| P3-10 | ORDER | heavy | The door's hooks (pack code) run twice for a paid firing: once for the tick's hold (core-gate `call.rs`, `hold_before`) and once for the firing's own run (`call.rs`, `go_on`, called by `tick/due.rs`, `fire`); both go through `to_the_hold`. A hook whose answer differs between the two is the case of core-gate's P3-11. The mend is one flight for the hold and the run. |
| P3-17 | TABLE-GAP | medium | `HOLD_LIFE` has a row the design's table (step 3, 1.11) does not have: "given back, hold, held". The baseline test `the_tables_have_no_faults_and_name_every_invariant_they_keep` holds the new condition: spent and written off are ends, given back is not and allows only the hold. |
| P3-18 | TYPE-GAP | medium | MENDED in run p3-line-4: the hold's row is kept in the stored form (`Draft::in_form`, read by the one strict reader, `hold_row_of`); `take` carries a default and is left out of the bytes of a first take. Not read any more: a hold row written positionally before that run (no vault holds one). The line, count and work rows of Line are still positional. |
| P3-19 | CROSS-NOTION | medium | Three callers still give back "the take the view shows" (`give_back`): the outcome of a send (core-gate `effect/step.rs`), the verb `line.give_back` (core-gate-bodies `core_body/line.rs`) and the door's own refusal (core-gate `call.rs`: its flight keeps the hold's id alone). To name the take, the intent's journal and the flight must carry it. Only the tick names its take. |
| P3-20 | SILENT | medium | MENDED in run p3-line-4: a hold that was given back binds nothing. The act takes its hold again on the line and at the amount asked now, whatever the given-back hold named; LN-6 refuses another line or amount only while the hold stands (held, spent or written off). |

## The mail wave, run p3-line-2 (1 Dec 2026)

The mend of the paid job's hold at the tick, after the second reading of run p3-line-1.

- **A hold that was given back never blocks a new try** (CHOICE C75; `hold.rs`, `hold_within`). Of the two forms, built:
  Line holds again for an act whose hold was given back. The hold's row is written again as held under the same id
  (the id is made from the act), expecting the given-back row as it was seen, with the cap and the Grant's maximum
  checked as they stand now. Why this form: it is one condition in Line and the call door stays as it is (its hold is
  for the act); a hold for the try would give one act two holds, the tick's for the try and the door's own for the
  act. LN-6 is read as "at most one hold HELD for one act's id at any moment", and a given-back hold is not held. A
  hold that is spent or written off still answers as before (`Exists`, or `line.act_has_a_hold` for another request).
- **The repeat of a landed act** is Run's rule (core-run `paid.rs`, `landed`): Line takes no second hold and spends
  nothing; the tick hands Run the act's spent hold and the try is claimed with it.
- **No hold is left by a firing that did not run** (core-gate `tick/due.rs`): the armer's Grant and Run's own claim are
  asked before the hold; a hold whose claim is then refused, or does not land, is given back in a commit of the firing.
- **One order at the door** (core-gate `call.rs`, `to_the_hold`): the tick's hold is taken after the door's own
  judgement, hooks and wait; a paid firing that would wait for an ask is refused `gate.paid_firing_would_wait`.

| id | kind | weight | one line |
|---|---|---|---|
| P3-6 | SILENT | medium | The lookup reads every line row of the machine, so ONE line row that does not read, whatever its unit and wherever it sits, refuses every act that pays from the line of its place with `line.row_unreadable` (its unit and place cannot be told, so it may be the nearest). A line the act names is read by its own row alone and is not reached. |
| P3-7 | CROSS-NOTION | heavy | Not built here, the lead's to order: the payer's permission for a line another person pays (`TRIAL[join-payer-rung]`). Until then a pack's paid job holds only on a line its own holder pays. |
| P3-8 | TABLE-GAP | medium | Not built here: a close of a line (see P3-1). |
| P3-9 | SILENT | light | A hold taken again overwrites the given-back row: the row counts its takes (run p3-line-3) and no longer says why the earlier take was given back; the receipts of the two commits do. |

## The mail wave, run p3-line-1 (1 Dec 2026)

- **The lookup of the line of a place**, `line_of_place(view, place, above, unit)` in `src/place.rs`: for a verb that
  declares `PayerLine::OfPlace` and for a job declared paid (card T17). The Gate hands in the act's place and the
  ancestors of Scope's chain of parents, each with its distance; the unit is the quote's name. The rule: the one line
  of that unit at the place itself, else at the nearest place above it; two lines of the unit equally near (at one
  place, or at two parents equally far) are refused with `line.two_lines_of_place` and both ids, never a pick; a line
  row that cannot be read refuses, because it may be the nearest; `None` when no line of the unit is at the place or
  above it (the Gate's word `gate.no_line_of_place` stays for that). The judgement sorts by nearness and line id, so
  it is the same for every order of the rows and of the parents.
- **Who pays is not judged in the lookup.** The line found goes through `judge_payer` as a line the input names does:
  another payer's line at the place is found only for that payer to be asked, and a maximum of the caller's Grants on
  it still binds (gate G1's case 4 for a line the act did not name).
- **Joined**: core-gate-read `money_judged` calls it for `LineRead::OfPlace` (`TRIAL[gate-g3-20]` is gone); the tick
  takes the hold of a job declared paid before its work is claimed and hands it to Run in `DueStart`
  (`TRIAL[gate-g7-tick-17]` is gone). The hold is the firing's act's own (LN-6), taken by the call door as for every
  paid act, so the act's run finds it and its commit settles it.
- **Tests** (`src/tests/line_of_place.rs`):
  `the_line_of_a_place_is_the_same_in_every_order_of_the_rows_and_is_the_one_nearest_line_of_the_unit` (the promise:
  one answer for every order; never another unit's line; never one of two equally near),
  `another_payers_line_found_at_the_place_asks_that_payer_and_never_slips_the_callers_maximum` (gate G1's case 4),
  `the_nearest_line_of_the_unit_is_read_from_the_store_and_two_at_one_place_are_refused_by_name` (the door on a Store).
  Through the real Gate, in core-gate `src/tick/paid_line_of_place.rs`: a verb that pays from the line of its place,
  and an installed pack's paid job at a tick, each with a line and without one.

| id | kind | weight | one line |
|---|---|---|---|
| P3-1 | TABLE-GAP | medium | Step 3, 1.11 has no move that closes a line and `LineRow` has no such state: every line row that reads is open, so "a closed line is never found" has no case a test can produce. When a close is designed, the filter of `nearest_line` is the one place it enters. |
| P3-2 | CONTRACT-GAP | medium | "Above" is the place itself and the places of its project's ancestors, matched by equal place. A line at a wider place of the same world (the whole world, for an act in one facet or project of it) is found only when that place is on the chain: the design does not say how a wider place ranks against a parent. |
| P3-3 | CROSS-NOTION | heavy | A pack's paid job holds only on a line its own holder pays. The Gate proves no payer's permission yet (`TRIAL[join-payer-rung]`), so a line the Owner pays answers `line.payer_must_be_asked` at the tick and the job does not fire. |
| P3-4 | SILENT | medium | MENDED in run p3-line-2 (see above). As it was: The tick's hold of a paid firing is taken before the claim. When the firing's act is then refused before the call door's own hold step, or is held for an ask and dropped, the hold stays held: the door gives back only the hold its own flight took. The same occurrence firing again finds it (LN-6); otherwise a person lets it go. |
| P3-5 | SILENT | light | The unit is matched by its name (the quote carries a name and no class): two lines of two classes under one name at one place are refused as two. |

## The core wave, run b14-line-5 (1 Dec 2026)

- **Gate G1, case 4, for any order of steps**: two payers, each with a line of its own, hold, settle and let go in any
  order; a model of both counts runs beside the Store. A hold naming the other payer's line without that payer's
  permission asks that payer and writes nothing; an admitted hold never passes the maximum the caller's own Grants carry
  on the line it names; each count moves only by the holds the model admits on that line. In its own file
  `src/tests/two_payers.rs`:
  `naming_another_payers_line_neither_spends_nor_slips_the_callers_maximum_in_any_order_of_two_payers`. With the
  maximum dropped in `hold_as` it fails at once.
- **The over-cap refusal** no longer promises that raising the stricter cap lets the hold through (with caps 10 and 20 and
  a hold of 30, raising 10 still leaves 20): it says a hold must fit every cap in force and names the Setting at the
  line's item and at the vault.
- **Old-fix ids named where they are held**: LN18 and LN19 had no line of their own; LN6, LN7, LN8, LN11, LN15 and LN20
  were named only here. Each is now in the doc comment of a test, or below with why it fell away. New tests for LN15 and
  LN20 in `src/tests/count_rows.rs`.

## The core wave, run b14-line-4 (1 Dec 2026)

- **No cap is Setting's absent value** (card T30): `cap_key()` is `KeyDecl::new(line.cap, Value::Absent, Int(0),
  SmallerIsStricter).absent(AbsentEnd::Loosest, ValueType::Int)`. Setting reads, meets and classifies the absent value at
  the loosest end, so switching a cap on or lowering it still tightens and raising or clearing it loosens. Every number,
  `i64::MAX` too, is a finite cap (`the_largest_number_is_a_finite_cap_and_no_cap_is_the_absent_value`). `NO_CAP` is no
  longer read or written by Line; it stays, hidden, as `TRIAL[join-no-cap]` because a test of the Gate still names it.
- **A row Setting cannot vouch for reads zero, at any place of the chain**: Setting's read gives the worst standing of
  the rows that took part, so a row in conflict or unreadable at the item or at the vault makes the line read zero even
  when a lower healthy cap at the other place decides the meet. One test per case, in `src/tests/cap_standing.rs`:
  `a_cap_row_in_conflict_at_any_place_of_the_chain_reads_zero`, `a_cap_row_that_cannot_be_read_at_any_place_of_the_chain_reads_zero`.
- **The order property is named for what it proves**, the rule `may_change`:
  `the_rule_may_change_lets_only_the_owner_or_his_naming_grant_raise_or_clear_a_cap` (was
  `a_cap_switched_on_or_lowered_tightens_and_only_the_owner_raises_or_clears_it`, not a baseline). Its values now include
  `i64::MAX`. The door that applies the rule to a write is the Gate's `setting.set` and `setting.clear`; its test is the
  Gate's. The taint assertion left the property: `relaxed_risky` reads at the vault and cannot see an item's value; the
  vault test keeps it.
- **The over-cap refusal** names the stricter of the item's and the vault's rows, not the item alone.
- **LN22 (an erased payer) is a question, not code.** The design says a Line removes an erased party's references in the
  erase transaction without changing the spend of others, and names nothing a line does once its payer is gone: refuse
  every new hold, close, or pass to another payer. Until it does, the line row keeps a required payer and nothing is built.

## The core wave, run b14-line-3 (1 Dec 2026)

- **One value per line** (card T28): `line.cap` is a family key: one `Int` per line at the line's item
  (`cap_place(line)` = `SettingPlace::Item(line id)`), read with `ReadAt::item`. The key also admits the vault (the
  walk's item 8.3 sets every key there): a vault row caps every line, met with each line's own row, so it only tightens
  (`a_cap_at_the_vault_binds_every_line_and_only_tightens`). The one map, its `*` entry
  (`EVERY_LINE`) and `cap_entry` are gone; `TRIAL[line-2]` and `TRIAL[seam-family]` are resolved.
- **A cap is ordered** (`SmallerIsStricter`): the default `NO_CAP` (`i64::MAX`) stands for "no row", wider than any
  number; the strictest is zero. Switching a cap on or lowering it is a tightening (Setting's `classify_change`), and no
  cap value ever shows as a relaxed risky Setting (`relaxed_risky` reads the default, which nothing is looser than);
  raising or clearing a cap loosens, and `may_change` lets only the Owner, or a Grant of the Owner's that names
  `line.cap`, make it. One property over (old cap, new cap):
  `a_cap_switched_on_or_lowered_tightens_and_only_the_owner_raises_or_clears_it`.
- **Fail closed stays**: a row that cannot be read (does not decode, marked unreadable, holds no whole number), a lost
  default and a negative value read zero; a slot Setting reports in conflict reads zero. With an order two caps switched
  on at once are no conflict: Setting's fold meets them, so the line reads the smaller, with or without an earlier value
  both saw, and a cap beside a clear stands (`two_caps_switched_on_at_once_read_the_stricter_never_no_cap`, which
  replaces run 2's two conflict tests, the ignored one included; B14-7 is closed for Line).
- `ln_4_an_effect_that_can_make_money_leave_needs_a_hold` checks `Hold { capped: true }` exactly for the three unit
  classes again, while `capped` is in the Gate's contract (`TRIAL[join-capped]`).

## The core wave, run b14-line-2 (1 Dec 2026)

- **A maximum only tightens; the payer's permission is a value of its own** (the second reader's HIGH finding on
  `hold_as`: Grant's `give` and `narrow` accept a line id without asking its payer, and the Gate's merged maxima are not
  the proved caller's own). `Caller { person, permission, maxima }`: `permission` (`PayerPermission`, line -> the payer
  whose word the Gate proved, from Grants given by that payer or one above it that stand now) is the only thing that opens
  another payer's line, and only when the payer it names is the line's payer now; `maxima` only bound one hold.
  Property: `ln13_no_content_of_the_maxima_makes_another_payers_line_spendable`.
- **`AskPayer` stays typed up to the Gate**: `hold_as` answers `CallerHoldAnswer::AskPayer(PayerRequest { payer, hold })`
  with the payer's full id (Check-in's ladder asks it) and holds nothing. `PayerVerdict::maximum()`, which turned it into
  a refusal with a shortened id, is gone. `CallerHoldAnswer` stands apart from `HoldAnswer` only until the Gate calls
  `hold_as` (`TRIAL[join-payer]`).
- **A cap that cannot be read is zero.** `line.cap`'s strictest value is `{"*": 0}` (`EVERY_LINE`): every read that falls
  to the strictest (a lost default, a row that cannot be read, the row the rooting signs for an unreadable one) caps every
  line at zero. A conflict in the vault's slot (standing `Conflict`, the last value both heads saw standing) reads zero
  too. No entry is still no cap (the ruling on brakes). One test per read; the conflict whose heads share no earlier value
  is ignored with its reason: Setting's projection writes no row for it, so no reader can see it (B14-7).
- **The cap key is RISKY** (`KeyDecl::risky()`): it guards money leaving.
- **One value per line** (card T28): Setting's family of keys is not in this tree; the read of one line's value is a
  stand-in (`TRIAL[seam-family]`, `cap_value_in_force`) with the three answers the family's item will give: no entry,
  a value, cannot say.
- `PORTED FROM` marks on every PORT and REWRITE piece, each checked against the old file's FIX comments (the table
  "Old-fix properties" below).

## The core wave, run b14-line-1 (1 Dec 2026)

- **The caller and the payer, as values** (draft.md, "Defects found in the trial core", "Money leaving"). `Caller { person,
  maxima }` (the caller who acts, an agent being its own person; the maxima its Grants carry, line by line), `judge_payer(caller, line)` ->
  `OwnLine { maximum }` | `Granted { maximum }` | `AskPayer { payer }`, and `hold_as(view, here, caller, request, cap)`.
  A line of another payer that no Grant of the caller names is refused with `line.payer_must_be_asked` and nothing is held;
  the maximum is the caller's on the line named, so naming another line never slips it. The old `hold(.., GrantMaximum)`
  stays for the Gate's call (`TRIAL[join-payer]`).
- **Brakes are off by default** (the owner's ruling of 30 Nov 2026 on holds, caps, rations and expiries). `line.cap`'s
  default is the empty map and means no cap, for every unit; the key refuses no work. A line with no entry is never refused
  for a cap. An entry that is not a whole number, or a row of the Setting that cannot be read, reads zero: a cap somebody
  switched on is never read as off. Money already held stays held under a lower cap; an unknown outcome stays held.
  `TRIAL[line-9]` is resolved (no unit carries a cap of its own); the word `line.cap_missing` is gone.
- An over-cap refusal names the Setting and its entry that would let the hold through.

| id | kind | weight | one line |
|---|---|---|---|
| B14-1 | CONTRACT-GAP | heavy | The Gate (core-gate-read `money`, core-gate `hold_money`) still calls `hold` with the maximum looked up by the line named; G1's fourth test passes only once it calls `hold_as` with the caller, the payers' permission and the maxima. |
| B14-2 | CROSS-NOTION | heavy | The payers' permission is the Gate's to prove: the lines whose payer (or one above it) gave the proved caller a Grant that stands now. Grant's `Allowed` does not say who gave a Grant; until it does, the Gate cannot build `PayerPermission`. Line no longer reads a maximum as the payer's word. |
| B14-3 | TYPE-GAP | medium | RESOLVED in run b14-line-3: the cap is a family key, one ordered `Int` per line at its item. |
| B14-7 | CROSS-NOTION | medium | CLOSED for Line in run b14-line-3: an ordered key has no conflict; Setting's fold meets two heads, with or without a common earlier value, so the stricter cap stands. |
| B14-8 | CROSS-NOTION | medium | RESOLVED in run b14-line-3: with one `Int` per line, `SmallerIsStricter` and the default `NO_CAP` (the absent value since run b14-line-4), a cap switched on tightens and never shows on the taint line. |
| B14-9 | SILENT | light | RESOLVED in run b14-line-3: the entry `*` is gone with the map. A row of `line.cap` at the vault (declared, written by nobody by default) caps every line, met with each line's own row: it only tightens. |
| B14-10 | CROSS-NOTION | medium | `line.cap` is risky, but the Gate's change paths (core-gate-bodies `core_body/setting.rs`, the signed fold in core-gate-read `fold.rs`) do not yet call `may_change` with the mark in force; until they do, the mark is declared and not enforced at the Gate. |
| B14-11 | SILENT | light | RESOLVED in run b14-line-4: no cap is the absent value; a row at `i64::MAX` is a finite cap. |
| B14-4 | TYPE-GAP | medium | Card T28, the unit's two parts: `UnitClass` still mixes what is counted (money, seconds) with how it is paid (cash, credit). The stored form needs a new version: `counts` and `pays`. Not built. |
| B14-5 | SILENT | light | `HoldNeed::Hold { capped }` is true for every unit and says nothing (`TRIAL[join-capped]`). |
| B14-6 | CONTRACT-GAP | light | LN22 (erase removes party references without changing the spend of others) has no code in Line: the design names nothing a line without a payer does, so `LineRow.payer` stays a required `Id` (run b14-line-4, the question above). Once it does: a new optional field (`serde(default, skip_serializing_if)`) and the erase transaction's seam (who calls Line, with what). |

## Built

The fixed surface (`LineId`, `HoldId`, `HoldState`, `HoldSummary`) is unchanged. Modules: `rows` (rows, keys, reads),
`hold` (table 1.11 for a hold and its moves), `issuer` (the issuer's row of the table, the check, the hand-on, opening a
line), `line` (the cap as a Setting, the Grant's maximum, `needs_hold`).

- **The line** (`LineRow`, table `line.line`): who pays (`payer: Id`), the unit (`Unit { class, name }`, `UnitClass` =
  cash in a currency's minor unit, credit, seconds of compute; the name is declared, e.g. `usd`), the place, and the issuer
  and its generation as data. `open_line` (an Owner's act; the issuer named, or the home machine by default; one act opens
  one line; generation 1 with a count of zero). `read_line`.
- **The count** (`CountRow`, table `line.count`, keyed by line then generation): held, spent, the issuer of that
  generation, and the list of its holds that are held (`out`). `read_count`; `read_line_count` sums every generation, and
  refuses if a count row cannot be read.
- **The cap** is the Setting `line.cap` (`cap_key()`, a `core_setting::KeyDecl`, RISKY): a family key, one `Int` per line
  at the line's item (`cap_place`), `SmallerIsStricter`. The default is the key's absent value, at the loosest end: no line has a
  cap. The strictest is zero. `cap_in_force(view, keys, line)` reads it through `value_in_force` at `ReadAt::item` (Line
  reads Setting itself, step 2 4.3) and gives `Cap::AtMost(n)` for a number, `Cap::Uncapped` for the absent value. A
  negative value, an unreadable row, a lost default and a row in conflict or unreadable anywhere on the chain read zero;
  two caps switched on at once read the smaller.
- **The hold** (`HoldRow`, table `line.hold`, keyed by `HoldId` = the id of the act or the try it is for) and the work's
  one held hold (`WorkRow`, table `line.work`). Table 1.11 as `HOLD_LIFE` (seven rows) and `ISSUER_LIFE` (two rows), with
  `HoldStage` and `HoldMove`, `IssuerStage` and `IssuerMove`; every move calls `go` before it builds its batch.
  - `hold(view, here, request, cap, grant_max)` -> `HoldAnswer::Held { batch, hold }` | `Exists(summary)` (a replay, GA-3)
    | `AskIssuer(IssuerRequest)`. `hold_as(view, here, caller, request, cap)` judges the payer first and answers
    `CallerHoldAnswer::Answer(HoldAnswer)` or `CallerHoldAnswer::AskPayer(PayerRequest)`. Refused: another unit, zero, the act already has another hold, the work has a held hold,
    the amount passes the Grant's maximum, held plus spent plus the amount passes the cap (summed over every generation),
    an issuer not in the vault.
  - `settle` (the effect confirmed; no cost reported pays the whole hold), `settle_late` (a receipt for a hold whose outcome
    was unknown), `give_back(why: NotHappened)`, `write_off(now, bound)` (after the pack's bound, measured from the hold
    row's stamp), `on_unknown_outcome` (writes nothing; the hold stays), `record_charge` (money that left by hand: a spent
    entry with no hold before it, not judged against the cap).
  - Every move that changes the count expects the count row's version (and the hold row's, the line row's, the work
    row's, as each applies). A replay that changes nothing answers an empty batch. A receipt after a write-off answers an
    empty batch (evidence, charges nothing).
- **The issuer.** `issuer_is(issuer, &ThisMachine { machine, machines: &MachinePart })` -> this machine, another machine, or
  refused (not in the vault). `check_issuer(view, line, generation, here)`: "this machine is the issuer of this line in
  this generation". A hold asked on another machine answers `IssuerRequest { issuer, generation, hold }` as data;
  `issuer_unreachable(&request)` is the refusal when the path fails (LN-7). `move_issuer(view, here, line, to, basis)`
  with `HandOnBasis::EndOfGeneration`, `EveryHoldSettled` (both applied on the current issuer) or `IssuerRemoved` (applied
  on the machine that takes the line over, only when Machine's part says the issuer was removed): the next generation
  with `to`; a removed issuer's generations pass to `to` with their held holds.
- **`needs_hold(unit, charged, money_can_leave)`**: no hold when the verb says money cannot leave or when the work is on
  the owner's own machine (declared by the caller of `needs_hold`, never inferred); else a hold.
- `kinds()`: the four kinds all travel (other machines read status from them and decide nothing), over a live vault the
  live rows stand. `INVARIANTS` LN-1 to LN-8. `words()` (22 words, all `line.*`).
- Tests: 31, all pass (20 of the trial, 4 of run b14-line-1, 4 of run b14-line-2, 3 of run b14-line-3). Named after the invariants: `ln_1_two_requests_at_once_on_one_store_one_lands_the_other_is_stale`
  (two batches from one view; the second is `store.stale`; tried again it is `line.over_cap`), `ln_1_only_the_issuer_writes_a_line`,
  three `ln_2_*`, `ln_3_*` (with a settle and a give-back racing from one view), `ln_4_*`, two `ln_5_*`, `ln_6_*` (with two
  tries of one work racing from one view), `ln_7_*`; and the hand-on, a removed issuer, a hold racing a hand-on, the Grant's
  maximum, the default issuer, the reads, the tables' faults, words and kinds.

## Old-fix properties (brief 14's ids, test by test; FIX comments of the old files)

| property | held by | old FIX |
|---|---|---|
| LN13 payer only from verified funding | `naming_another_payers_line_neither_spends_nor_slips_the_callers_maximum_in_any_order_of_two_payers` (gate G1, case 4), `ln13_no_content_of_the_maxima_makes_another_payers_line_spendable`, `the_payer_is_judged_from_the_caller_and_the_line_as_values` (the Gate's half: B14-1, B14-2) | wallet.rs FIX 7766 |
| LN14 one bound line, no switch of payer | `ln13_naming_another_payers_line_neither_spends_from_it_nor_slips_the_callers_maximum` (a hold is on the line named; a refusal holds nothing elsewhere) | spend_record.rs FIX 7766, host.rs FIX 7766 |
| LN2 fits every current cap | `ln_2_a_hold_is_admitted_only_within_the_cap_and_held_is_neither_spent_nor_free`, `a_cap_switched_on_at_zero_refuses_every_hold`, `a_lost_default_reads_zero_never_no_cap`, `an_unreadable_row_reads_zero_never_no_cap`, `two_caps_switched_on_at_once_read_the_stricter_never_no_cap`, `the_rule_may_change_lets_only_the_owner_or_his_naming_grant_raise_or_clear_a_cap`, `a_cap_row_in_conflict_at_any_place_of_the_chain_reads_zero`, `a_cap_row_that_cannot_be_read_at_any_place_of_the_chain_reads_zero`, `the_largest_number_is_a_finite_cap_and_no_cap_is_the_absent_value`; "caps shared with sibling calls" fell away with the tree of lines (pools: DROP) | none |
| LN7, LN11 settle a held hold, at most what was held, usage kept | `ln_3_a_hold_is_settled_once_and_never_for_more_than_was_held`, `a_cap_switched_on_below_what_is_held_keeps_held_money_held` | none |
| LN8, LN9 unknown stays held; pending keeps its hold | `ln_5_unknown_is_never_zero_and_never_given_back`, `ln_5_a_late_receipt_charges_a_hold_whose_outcome_was_unknown` | none |
| LN10 counted once | `ln_2_a_charge_recorded_by_hand_may_pass_the_cap_and_then_nothing_new_is_held`, `ln_3_...` (replays write nothing) | none |
| LN6 one hold per act, a new act a new hold | `ln_6_one_act_has_one_hold_and_one_piece_of_work_one_held_hold` | none |
| LN1 one issuer per generation; an old generation cannot spend | `ln_1_*`, `the_issuer_is_handed_on_to_a_new_generation_and_the_old_one_settles_what_it_holds`, `a_hold_and_a_hand_on_from_one_view_do_not_both_land`, `an_issuer_removed_for_good_hands_its_holds_to_the_machine_that_takes_the_line` | none (allocation.rs) |
| LN16 free routes declared | `ln_4_an_effect_that_can_make_money_leave_needs_a_hold` | none (doors_caller.rs) |
| LN21 the refusal names the cap | `ln_2_a_cash_line_starts_at_zero_and_credit_spends_freely` | none |
| LN5, LN12 the effect after a committed hold; settle with the outcome | the Gate's: walk `ga_7_money_held_before_an_effect_is_settled_once_after_it` | none |
| LN15 usage in the line's own partition | `the_rows_of_a_lines_usage_sit_at_the_lines_place_whoever_pays` | none |
| LN22 erase removes party references | not built: the design names nothing a line without a payer does, and no erase seam calls Line (B14-6) | spend_record.rs FIX 11777 |
| LN3, LN4 child holds, nearest open ancestor | fall away: the core keeps no tree of lines | none |
| LN17 usage-only work | falls away: work that records quantities only is a pack's (budget presets and billing); the core takes a hold only where the verb's declaration says money can leave (`needs_hold`, LN16's test) | host.rs FIX 7767 (walletless allocations, resident shares) |
| LN18 quotes of valid terms only | falls away in part: terms, offers, routes and prices are quoted by a pack (the old quoting code is a DROP); the part the core keeps, a hold quoted in the line's exact unit or refused, is `a_quote_in_another_unit_or_of_nothing_is_refused` | FIX 11768 (route ids: Model's) |
| LN19 measured usage and pricing evidence kept, money unknown when it cannot be priced | falls away in part: pricing and currency are a pack's; the part the core keeps, a reported cost above the hold kept as evidence and a reply with no usage paying its whole hold (never zero), is `ln_3_a_hold_is_settled_once_and_never_for_more_than_was_held`; an overflowing count refuses (`line.count_overflow`) | none |
| LN20 totals match the entries, incomplete when one cannot be read | `a_count_row_that_cannot_be_read_makes_the_total_refuse_never_a_guess` (the total refuses, never a sum without the row); the totals and room a pack shows are the pack's | none |

## Not built as designed

- **TRIAL[line-1]** Step 3, 1.11 has a fourth end, "written off". The fixed `HoldState` has three. Built: `HoldStage::WrittenOff`
  in the row; a summary shows it as `GivenBack`, since it charges nothing and frees room. Run and Check-in, which read
  the summary, cannot tell a write-off (the effect may have happened) from a give-back (it surely did not). `HoldSummary`
  also has no charged amount.
- **line-2** resolved in the core wave (run b14-line-3): the cap is one ordered value per line at its item (card T28).
- **TRIAL[line-3]** "Refused when held plus spent plus this amount would pass the cap, or a maximum the caller's Grant carries"
  (step 3, 1.11) reads as one sum. Today's code and ruling L10-31-STARTER make the maximum a per-job bound
  (`crates/oneiron/src/gpu_job/allowance.rs`, `start.rs:186-208`). Built: two checks; the maximum bounds one hold, the cap
  bounds the line's sum.
- **TRIAL[line-4]** The table's fifth row holds two moves with two ends; written as two rows. Its fourth row ("(nothing)")
  is the row `HeldOutcomeUnknown --Wait--> Held`. "Held, the outcome is not known" is not stored: it is the Gate's
  knowledge of the effect (1.17), and the Gate says which row applies by calling `settle` or `settle_late`/`write_off`.
- **TRIAL[line-5]** The table has no row that makes a line. Added `NoLine --OpenLine--> Issuing`.
- **TRIAL[line-6]** The table moves the issuer "at the end of a generation, or after every hold that is out was listed and
  settled", and says nothing of an issuer gone for good. Built a third basis, `IssuerRemoved` (see the trial points).
- **TRIAL[line-7]** "Never more than was held": the charge is `min(cost, held)`. For seconds of compute the node's cutoff makes
  that true. For a paid model call or a send, a provider can bill more than was quoted; that money has left, and the count
  does not show it. Built: the reported cost is kept on the hold (`reported`); the count follows the table. The design has
  no row for money that left beyond its hold.
- **TRIAL[line-8]** With no root, Machine's part is empty (step 2, 4.5 start C), so `is_in` is false for the one machine and
  Line refuses every hold. Built that way, since it is the safe reading and only `is_in`/`home` were allowed.
- **TRIAL[line-9]** resolved in the core wave: no unit carries a cap of its own, so how a unit is paid no longer decides a cap.
  "Seconds of compute" still says what is counted, not who pays (B14-4).
- **TRIAL[line-10]** "The count per line" is kept per (line, generation), so that each count row has one writer (that
  generation's issuer). The line's count is the sum (`read_line_count`).
- **TRIAL[line-11]** "Move the issuer: an Owner". Built: the move on the bases `EndOfGeneration` and `EveryHoldSettled` must be
  applied on the current issuer, so that it stops in the same write; the new issuer can only write after it has the row.
- **TRIAL[line-12]** LN-6 "whichever machine or try asks: the issuer refuses a second": one piece of work whose tries pay on two
  lines with two issuers is checked on two stores, and both pass.

## The four trial points of the brief

- **Can "one issuer per line" be held by rows alone, on machines whose copies have not met?** For new holds, yes, under two
  conditions built here: every write of a generation is made on that generation's issuer (count rows are per generation,
  line-10), and the hand-on is written on the old issuer (line-11). A machine that is behind may read an older generation's
  count; that is safe, because held plus spent of a handed-on generation only goes down (a settle charges at most what was
  held, a give-back and a write-off charge nothing). Rows alone do NOT hold it in three cases: (1) the issuer is gone and
  an Owner moves it elsewhere: a row the old issuer wrote before its removal may arrive after the takeover and meet the new
  issuer's rows; (2) two Owners on two machines take over one line at once: two issuers of one generation; (3) LN-6 for
  one work across two issuers (line-12). These need a hand-on that is a signed act the fold orders, not a row.
- **What settles a hold when the issuer is gone for good?** Nothing in the table. Built: after Machine's part shows the
  issuer removed (a signed act every machine folds), an Owner moves the issuer on the machine that takes the line over;
  it takes over the old generations' counts and their held holds, settles them on receipts and writes them off after the
  pack's bound (LN-5). While the old issuer is only unreachable nothing moves (LN-7: no election), and the room its holds
  keep is lost to the line until he removes that machine.
- **Is a Grant's maximum one check with the Setting's cap, or two?** Two (line-3). Read as one sum, one agent's maximum would
  be used up by other callers' holds on the same line. A maximum over what one Grant has held and spent would be a third
  check with a count per (line, Grant); not built.
- **Does the unit of a line need a notion the core does not have?** A currency is only a declared name; amounts are integers
  in its minor unit; a quote in another unit is refused; nothing converts. Missing: a price (Line takes the quoted integer
  as given; D2 makes the verb say how it is quoted, so the arithmetic is the pack's and is trusted); a currency's
  minor-unit exponent and the list of currencies (needed to show an amount, not to count it; the pack's views); and who
  pays (line-9). A line's unit probably wants two fields: what is counted, and whether it is paid in cash or credit.

## Open questions and choices marked

`CHOICE[C22]` (Line is a notion), `CHOICE[C95]` (the word "line" for every amount), `CHOICE[C68]` (presets, warnings, views,
bills stay a pack's), `CHOICE[C43]` (one issuer; nothing new while it cannot be reached), `CHOICE[C37]` (one hold per act,
one held hold per work, written before the act), `CHOICE[C75]` (a new act takes a new hold). No OPEN mark: none of the
open questions changes this crate.

## Invariants not tested here

- **LN-1** across machines whose copies have not met (step 3, 1.19 rank 3: a model across machines). Tested: the race on
  one Store, only the issuer writes, the hand-on and a hold racing it.
- **LN-4** that the effect does not start without its hold is the Gate's (and Secret's, which lends no paid key without
  it). Tested: `needs_hold`. One exception, by the money rule of the row that built it (need WEB-N2): a paid READ outside
  that no line covers is sent with no hold and recorded (`core_secret::broker::admit_uncovered_paid_read`).
- **LN-7** "cannot be reached" is the path's. Tested: the request as data, the refusal word, no election, a removed issuer.
- **LN-8** no pack keeps a count of money of its own: the pack contract (step 2, 5.2, 4.4) and the Gate's checks of tables.

## Lifted

No code was copied. Rules taken from a clone of the old engine and
the lift map (section 11): the claim is the hold, written in one write with the room check; a settle applies once, a
matching replay writes nothing and a different end is refused; the charge is `min(billed, reserved)` and a write-off
charges zero (ARCH-0083 7.3); the per-job maximum beside a Grant (`crates/oneiron/src/gpu_job/allowance.rs`,
`crates/oneiron/src/gpu_job/start.rs:186-208`). The GPU line's pools, periods, draws and presets stay with the compute pack.

## For the lead

- **Machine.** The tests make a `MachinePart` through its serde layout (a mirror in `tests.rs`), because `admit` needs a
  `core_secret::PublicKey` and Line may not lean on Secret. If `MachineRecord` changes shape, `part()` in the tests fails
  with a plain message. A test constructor in `core-machine` would remove the mirror.
- **Machine, no root** (line-8): the Gate must hand a part that holds this machine, or Machine must say "no root, one
  machine", or Line holds nothing on such a vault.
- **Setting and the Gate** (B14-10): a change of `line.cap` is judged with `may_change` on the mark in force, at both
  change paths.
- **Fixed items** (line-1): `HoldState` has no `WrittenOff`; `HoldSummary` has no charged amount.
- **The Gate** must: read the cap with `cap_in_force` and hand it in; hand the caller as `Caller { person, permission, maxima }` to `hold_as` and pass `AskPayer` to Check-in's ladder (B14-1, B14-2); apply a
  hold's batch in its own commit before the act's (C37); forward `AskIssuer` through the path and answer
  `issuer_unreachable` when it fails; settle in the commit of the outcome, or at `tick`; call `write_off` only for an
  Owner and `settle_late`/`write_off` only when its effect stood at unknown; hand in the pack's write-off bound; hand
  Secret the hold before it lends a paid key.
- **Pack (D2)**: a verb that can make money leave declares the quote, the line and whether money can leave, which is what
  `needs_hold` takes with `Charged`.
- No outside crate added.

## Size

Code 1,288 lines (`src/*.rs` without `tests.rs` and `tests/`); tests 1,010 lines (34 tests). `tools/crate_seconds.sh core-line`
(4 jobs, run b14-line-4): check after a warm one-line edit 0.21 s, the workspace check after it 1.81 s, `cargo test -p core-line` 0.63 s.

## The Gate's sixth round (1 Dec 2026)

g6h-14 | CROSS-NOTION | medium | `open_line` with no issuer named takes the home in force (Machine's `effective_home`), not the pick alone: before any pick the machine that made the vault is the issuer, where it refused `line.no_issuer` (card T13). Walked through the Gate in `core-gate`, `walk::round_6`; with no home in force it still refuses `line.no_issuer` (the kept test `a_line_opens_with_the_home_machine_as_its_issuer_by_default`).

## The count of a hold is proved for every input (Wed 23 Dec 2026)

- money-proof-1 | CHOICE | medium | The arithmetic of LN-2 and LN-3 has one place: `LineCount::with_hold` (a hold within a cap) and `LineCount::closed` (its end), with `charged_for` (what a hold is charged), all in `hold.rs`. The lines were moved there from `check_room`, `hold_within`, `charge` and `close`, and every answer and refusal word is as it was. A refusal of the count is a plain word now (`CountRefused`), and the caller says it in the words it had, because a `Refusal` carries text and the proof is about numbers. Both functions are proved for every input: `tools/price_proof` (`take`, `close`), whose job judges an edit of `hold.rs`.
- money-proof-2 | NOTE | light | `with_hold` is asked twice for one hold, on two counts. `check_room` asks it with the cap, of the whole line (the sum over its generations). `hold_within` asks it with no cap, of the row of the line's own generation, which is the row it writes. The sum grows by exactly the amount, so what the first answer allowed is what stands after the second.
- money-proof-3 | NOTE | light | The second overflow check of a hold (`Overflow` in `with_hold`) can never fail under a cap: what fits a cap fits the count (`one_refusal` in `tools/price_proof/take/Proof.lean`). It STAYS: on a line with no cap it is the only guard.
- money-proof-4 | NOTE | light | What the proof does not say: a cap lowered later, `record_charge` and `import_hold` may leave a line over its cap, and are meant to; two holds of one moment are kept apart by the version each batch expects (LN-1, `ln_1_two_requests_at_once_on_one_store_one_lands_the_other_is_stale`).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: The line of a place is the line sitting at that place itself when one exists in the unit. Guard: `tests::line_of_place::a_place_with_its_own_line_uses_that_line_not_an_ancestors`. Break: in `src/place.rs`, `nearest_line`, `true => Some(0),` becomes `true => Some(u64::MAX),`.
- **cash leaves**: An open book is handed to nobody: the issuer is moved only after the book is frozen. Guard: `tests::switched_book::an_open_book_is_handed_to_nobody`. Break: in `src/cut.rs`, `may_hand_on`, `if read_book(view, line)?.is_some_and(|b| b.stage == BookStage::Open) {` becomes `if read_book(view, line)?.is_some_and(|b| b.stage == BookStage::NoBook) {`.
- **cash leaves**: A give-back repeated for an earlier take never gives back a later take of the same hold. Guard: `tests::hold_again::a_give_back_repeated_for_an_earlier_take_never_gives_back_a_later_take`. Break: in `src/hold.rs`, `give_back_loaded`, `if take < row.take {` becomes `if false && take < row.take {`.
- **cash leaves**: A hold judged from one view does not land after the issuer was handed on from that view. Guard: `tests::a_hold_and_a_hand_on_from_one_view_do_not_both_land`. Break: in `src/hold.rs`, `hold_within`, the line `.expect(line_key(&line.line), as_seen(Some(&line_seen)))` is deleted.
- **cash leaves**: A hold taken again after a give-back is admitted only within the cap as it stands then. Guard: `tests::hold_again::a_hold_that_was_given_back_is_taken_again_once_within_the_cap`. Break: in `src/hold.rs`, `hold_within`, `check_room(view, &line, request.amount, cap)?;` becomes `if from != HoldStage::GivenBack { check_room(view, &line, request.amount, cap)?; }`.
- **cash leaves**: A permitted hold on another payer's line never passes the maximum the caller's Grants carry on that line. Guard: `tests::a_permitted_hold_on_another_payers_line_never_passes_the_callers_maximum`. Break: in `src/hold.rs`, `hold_as`, `PayerVerdict::OwnLine { maximum } | PayerVerdict::Granted { maximum } => maximum,` becomes `PayerVerdict::OwnLine { maximum } => maximum, PayerVerdict::Granted { .. } => None,`.
- **cash leaves**: no election replaces a line's issuer while it is merely unreachable. Guard: `tests::ln_7_nothing_new_starts_while_the_issuer_cannot_be_reached`. Break: in `src/issuer.rs`, `move_issuer`, `if here.machines.is_in(&line_row.issuer) {` becomes `if false && here.machines.is_in(&line_row.issuer) {`.
- **cash leaves**: A cap row in conflict at any place of the chain makes the cap read zero. Guard: `tests::cap_standing::a_cap_row_in_conflict_at_any_place_of_the_chain_reads_zero`. Break: in `src/line.rs`, `cap_in_force`, `SlotStanding::Conflict | SlotStanding::Unreadable` becomes `SlotStanding::Unreadable`.

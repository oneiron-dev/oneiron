# core-line: notes of the builder (notion 13, Line)

check after a warm one-line edit: 0.42 s | tests: 1.38 s | lines of Rust: 2,175 (code 1,293, tests 882)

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
  "Old fixes, test by test" below).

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
| B14-3 | TYPE-GAP | medium | Card T28, one value per line: core-decls has no family of keys in this tree, so the cap stays one map with no order (`TRIAL[line-2]`) read through a stand-in (`TRIAL[seam-family]`). |
| B14-7 | CROSS-NOTION | medium | Setting's projection writes no row for a vault slot in conflict whose heads share no earlier value (slot.rs `agreed` gives the empty read); the read falls to the default and a cap two Owners switched on reads as none. Setting should keep the row at the strictest with standing `Conflict`. Test ignored with this reason. |
| B14-8 | CROSS-NOTION | medium | `line.cap` is risky and has no order, so Setting's `relaxed_risky` reads any cap switched on (and the strictest) as "relaxed" (`CannotCompare` is loose) and puts it on the taint line. With the family, one `Int` per line with `SmallerIsStricter`, a cap switched on tightens. |
| B14-9 | SILENT | light | The entry `*` (`EVERY_LINE`) exists for the strictest value; an Owner who writes `{"*": n}` caps every line that has no entry of its own at `n`. Nothing writes it by default. With the family of keys it goes. |
| B14-4 | TYPE-GAP | medium | Card T28, the unit's two parts: `UnitClass` still mixes what is counted (money, seconds) with how it is paid (cash, credit). The stored form needs a new version: `counts` and `pays`. Not built. |
| B14-5 | SILENT | light | `HoldNeed::Hold { capped }` is true for every unit and says nothing (`TRIAL[join-capped]`). |
| B14-6 | CONTRACT-GAP | light | LN22 (erase removes party references without changing the spend of others) has no code in Line: the rows keep `payer`. |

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
- **The cap** is the Setting `line.cap` (`cap_key()`, a `core_setting::KeyDecl`, RISKY): a Map from a line's id (hex) to
  its cap. The default is the empty Map: no line has a cap. The strictest is `{"*": 0}`: every line at zero.
  `cap_in_force(view, keys, line)` reads it through `value_in_force` (Line reads Setting itself, step 2 4.3) and gives
  `Cap::AtMost(n)` for an entry, `Cap::Uncapped` for none. A negative or non-number entry, an unreadable row, a lost
  default, the strictest and a conflict in the vault's slot read zero.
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
- Tests: 30, 29 pass and 1 ignored (20 of the trial, 4 of run b14-line-1, 6 of run b14-line-2; the ignored one waits for Setting, B14-7). Named after the invariants: `ln_1_two_requests_at_once_on_one_store_one_lands_the_other_is_stale`
  (two batches from one view; the second is `store.stale`; tried again it is `line.over_cap`), `ln_1_only_the_issuer_writes_a_line`,
  three `ln_2_*`, `ln_3_*` (with a settle and a give-back racing from one view), `ln_4_*`, two `ln_5_*`, `ln_6_*` (with two
  tries of one work racing from one view), `ln_7_*`; and the hand-on, a removed issuer, a hold racing a hand-on, the Grant's
  maximum, the default issuer, the reads, the tables' faults, words and kinds.

## Old fixes, test by test (brief 14's properties; FIX comments of the old files)

| property | held by | old FIX |
|---|---|---|
| LN13 payer only from verified funding | `ln13_no_content_of_the_maxima_makes_another_payers_line_spendable`, `the_payer_is_judged_from_the_caller_and_the_line_as_values` (the Gate's half: B14-1, B14-2) | wallet.rs FIX 7766 |
| LN14 one bound line, no switch of payer | `ln13_naming_another_payers_line_neither_spends_from_it_nor_slips_the_callers_maximum` (a hold is on the line named; a refusal holds nothing elsewhere) | spend_record.rs FIX 7766, host.rs FIX 7766 |
| LN2 fits every current cap | `ln_2_a_hold_is_admitted_only_within_the_cap_and_held_is_neither_spent_nor_free`, `a_cap_switched_on_at_zero_refuses_every_hold`, the four `*_reads_zero_never_no_cap`; "caps shared with sibling calls" fell away with the tree of lines (pools: DROP) | none |
| LN7, LN11 settle a held hold, at most what was held, usage kept | `ln_3_a_hold_is_settled_once_and_never_for_more_than_was_held`, `a_cap_switched_on_below_what_is_held_keeps_held_money_held` | none |
| LN8, LN9 unknown stays held; pending keeps its hold | `ln_5_unknown_is_never_zero_and_never_given_back`, `ln_5_a_late_receipt_charges_a_hold_whose_outcome_was_unknown` | none |
| LN10 counted once | `ln_2_a_charge_recorded_by_hand_may_pass_the_cap_and_then_nothing_new_is_held`, `ln_3_...` (replays write nothing) | none |
| LN6 one hold per act, a new act a new hold | `ln_6_one_act_has_one_hold_and_one_piece_of_work_one_held_hold` | none |
| LN1 one issuer per generation; an old generation cannot spend | `ln_1_*`, `the_issuer_is_handed_on_to_a_new_generation_and_the_old_one_settles_what_it_holds`, `a_hold_and_a_hand_on_from_one_view_do_not_both_land`, `an_issuer_removed_for_good_hands_its_holds_to_the_machine_that_takes_the_line` | none (allocation.rs) |
| LN16 free routes declared | `ln_4_an_effect_that_can_make_money_leave_needs_a_hold` | none (doors_caller.rs) |
| LN21 the refusal names the cap | `ln_2_a_cash_line_starts_at_zero_and_credit_spends_freely` | none |
| LN5, LN12 the effect after a committed hold; settle with the outcome | the Gate's: walk `ga_7_money_held_before_an_effect_is_settled_once_after_it` | none |
| LN15 usage in the line's own partition | rows carry the line's place; no test (one partition in this bench) | none |
| LN22 erase removes party references | not built (B14-6) | spend_record.rs FIX 11777 |
| LN3, LN4 child holds, nearest open ancestor | fall away: the core keeps no tree of lines | none |
| LN17 to LN20 quotes, prices, usage-only work, totals | DROP, pack policy; LN20's "unreadable is never guessed" is `read_line_count` refusing | host.rs FIX 7767 (walletless allocations, resident shares), FIX 11768 (route ids: Model's) |

## Not built as designed

- **TRIAL[line-1]** Step 3, 1.11 has a fourth end, "written off". The fixed `HoldState` has three. Built: `HoldStage::WrittenOff`
  in the row; a summary shows it as `GivenBack`, since it charges nothing and frees room. Run and Check-in, which read
  the summary, cannot tell a write-off (the effect may have happened) from a give-back (it surely did not). `HoldSummary`
  also has no charged amount.
- **TRIAL[line-2]** "Its cap is a Setting" (step 2, 3.1; step 3, 1.11). The cap belongs to one line, and the built Setting has
  places (vault, project, person, machine) but no key family (ARCH-0086's `item`, card T28's "one value per line"), and no
  order for a map of numbers. Built: one Map key with no order (`NotComparable`), whose missing entry is no cap. Cost: every change of a cap,
  raising or lowering, is "no safe move" (it asks), and two concurrent changes read the strictest (all caps zero) until
  settled. With items on a key with no order (ARCH-0086 1.2: "a read tries the item's row, then the row with no item") the
  cap could be a row per line.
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
  it). Tested: `needs_hold`.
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
- **Setting** (line-2): a key family (ARCH-0086 `item`), or a per-entry order for a Map of Ints, would let a cap be lowered
  without asking.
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

Code 1,148 lines (`src/*.rs` without `tests.rs`); tests 629 lines (20 tests). Last `nice -n 10 cargo check -p core-line`
0.4 s and `nice -n 10 cargo test -p core-line` 0.7 s after a touch of `lib.rs` (the first check with dependencies: 13 s).

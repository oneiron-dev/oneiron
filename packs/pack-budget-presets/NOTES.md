# pack-budget-presets: notes and hand-in (first build)

Three numbers, on the builders' machine (`tools/crate_seconds.sh pack-budget-presets`, one run of three checks, machine
shared with other builders, three runs): `cargo check -p pack-budget-presets` after a one-line edit 0.36 s, 0.75 s,
0.49 s; `cargo test -p pack-budget-presets` 2.20 s, 3.43 s, 2.72 s; 946 lines of Rust (395 of them tests).

## The gate (pack brief, section 6)

Nothing fires the host moment `BudgetHit` (the enum value is in the contract; no code of the Gate or of the base host
reaches a hook at a host moment), so no level is reached in a real vault. The rules each sentence rests on are proved on
the bench over the real store (`src/tests.rs`), and NOT as the gate's doors.

| # | Sentence (short) | State | Need | Bench test of the body's side |
|---|---|---|---|---|
| 1 | holds 30, 30, 30 of 100: marks at 50 and 80, `plan` once | NOT PASSED | G54, G84, BUDGET-N2 | `holds_of_thirty_thirty_thirty_mark_fifty_and_eighty_and_give_plan_once` |
| 2 | a hold given back tells nothing; a settle 40 to 96 tells `land` once and writes both marks | NOT PASSED | G54, BUDGET-N2 | `a_hold_given_back_tells_nothing`, `one_settle_from_forty_to_ninety_six_gives_land_once_and_writes_every_mark` |
| 3 | a cap raised to 200 removes the marks; a new period starts with none | NOT PASSED | G54, BUDGET-N2 | `a_raised_cap_and_a_new_period_tell_again`, `a_new_cap_removes_the_marks_above_the_share` |
| 4 | after a close and reopen nothing told again; a close before `budget.tell` commits, one telling later | NOT PASSED | G54, G177 | `two_moments_before_the_first_tell_commits_write_each_mark_once` |
| 5 | at 95 the payer has one notice that is no ask; a member reads no row of `budget.told` | NOT PASSED | G84, G10, BUDGET-N1 | none |
| 6 | an agent with no billing power reads its own line through `budget.left`, and no other | NOT PASSED | G151 | none (the body refuses `budget.line_not_read`) |
| 7 | money leaving: an act is refused only by the cap; no verb declares money or changes a count | NOT PASSED | G54 | `no_verb_declares_money_and_no_key_is_risky_or_refuses_work` (the second half only) |
| 8 | after a line is closed and its rows erased, no row of `budget.told` names it | NOT PASSED | G54 (and an erase of a line) | none |

The doors every pack owes (guide part 6), in `tests/budget/main.rs`, with `budget.tell` called by its one holder (the
Owner): `installed_and_used_with_no_step_by_hand` (marks written, a repeat writes none),
`close_reopen_and_tick_give_the_same_result_once` (nothing told again after a reopen; a raised cap's removal in one act),
`a_member_with_no_power_of_the_pack_reaches_neither_verb_here_nor_elsewhere`,
`an_erase_with_the_pack_switched_off_leaves_no_mark_of_the_line` (the line's bytes asserted in `budget.told` first).

## Old lines

| Piece | Mark | Old file (lines) | New |
|---|---|---|---|
| Which level is newly passed | PORT | `crates/oneiron-model/src/llm/budget/ladders.rs` (110; and `percent_used` of `ledger.rs`) | `src/ladder.rs` 165, of which reading `budget.levels` about 45 |
| What an agent is shown of its line | PORT | `crates/oneiron/src/dreamer_wake/legibility.rs` (40) | `forms::Left` 15; the body refuses until G151 |
| The words of the levels | COPY | `crates/oneiron-model/src/llm/budget/templates.rs` (54) | four files under `texts/`, word for word, and `lib.rs::texts` 12 |
| The declaration, the mark and the hook | REWRITE | none (the trial's `billing/src/ladder.rs` for `share_permille`, `rung_of`, `climb`) | `declaration.rs` 69, `body.rs` 139, the rest of `forms.rs`, `lib.rs` |

Lines of Rust added, tests apart: 555 (204 old lines; the REWRITE has no old file). Over the old count: the
declaration, the keyed mark and the hook are new by design.

Rules of `ladders.rs` kept, each a property: the share is used plus reserved (spent plus held), saturating, over the
limit, whole percent rounded down, at most 100, a limit of zero is 100 (`the_share_is_the_old_percent_used`); a level
fires when the share is at or above it, and once (`a_level_fires_once`); lowest first
(`levels_fire_lowest_first_and_the_highest_words_are_given`); `Silent50` is fired and gives no words
(`a_quiet_level_is_marked_and_gives_no_words`); each row (here each line) owns its fired set (the key is the line).
Changed by the brief: two levels in one step give the higher one's words (the old queue gave both); a mark measured
against another cap and above the present share is removed (the trial's `climb` reset at a new cap). Dropped as not
this pack's: the global pool ladder before the row ladders and `row_horizon` (a line has one cap, Line's), the template
ids (`budget.plan.80` and the rest; the texts are files), the steering channel (the hook's note).

## Choices
- CHOICE[cap-in-mark]: the brief says a mark holds "no amount"; it holds the cap it was measured against, so that a hold
  given back tells nothing (sentence 2) and a raised cap tells again (sentence 3). Only the cap; no held, no spent.
- CHOICE[payer-told], CHOICE[digest-words]: as the brief rules. The owner's digest and the resume preamble are files.
- `budget.tell` is called by the hook's enqueue under the pack's own Grant, or by a holder of its power: no role preset
  gives it, so only the Owner or a Grant of his that names it. It writes and deletes only at the act's own place. A
  holder can mark a level as told (a notice then not given): that is the Owner's own choice, and work is never refused
  by a mark. (The first build refused every call but the pack's own; the lead asked for the verb proved through the
  base host, and the Gate builds no hook's enqueue yet, BUDGET-N2.)
- `budget.tell` is declared as the brief says (`checkin.class.reversible_work`, `Undo::OneWay`), shown to the caller only
  until G84 gives the payer's notice a form.
- NOT DECLARED, by the guide over the brief ("declare nothing that no code ends in, reads or writes"; "offer a key only
  at a place where your code reads it"): the key `budget.show` (read by no code until an agent's turn is told to a pack,
  BUDGET-N3) and the receipt words `budget.plan`, `budget.land`, `budget.told` (a body's answer carries no receipt word).
  Each comes back with the core's change that gives it a reader.
- A level with a word other than `plan` or `land` marks and tells and gives no words (no file of that word).
- `budget.levels` is refused (`budget.levels_unreadable`, naming the key) when an entry is not a whole percent 0 to 100
  with a word and `nobody`, `agent` or `agent_and_payer`, or two entries name one share: at most 101 levels.

## What stays after an erase
Nothing of content and no row of the pack's: a row of `budget.told` holds a moment, a cap and two flags under a key
of the line, period and level; the Owner's erase takes it with the pack switched off. The line's key is an id: the
core's own rows keep it after the erase (the erase mark, the replica's carry, the receipts and the call of the tell
and of the erase), as they keep every erased key. That a LINE's erase takes its marks (sentence 8) needs the line's
row key in `BudgetHit` (G54); a next run then writes each mark naming the line's row as its source
(`put_table_row(.., &[line_row])`), so that the line's erase reaches it.

## Not done
- Every sentence of the gate (above). - `budget.show` (BUDGET-N3). - The payer's notice (G84). - Levels for each
  line (G88).

## Names other packs lean on
None lean on it. Its names are in the fan-out's NAMES file; the hook reads `BudgetHit`'s args as
`{ line: bytes, period: u64, held: u64, spent: u64, cap: u64 }` until the core gives the form (G54).

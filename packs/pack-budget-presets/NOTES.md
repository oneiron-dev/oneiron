# pack-budget-presets: notes and hand-in (first build, then a mend run after a second reading)

Three numbers, on the builders' machine (shared with other builders, load 45 to 48): `cargo check -p pack-budget-presets`
after a touched source file 1.29 s, 0.62 s, 0.71 s; `cargo test -p pack-budget-presets` 5.4 s, 6.4 s, 9.1 s (build and
run; the run alone 0.9 s); 1,002 lines of Rust (444 of them tests).

## The gate (pack brief, section 6)

Nothing fires the host moment `BudgetHit` (the enum value is in the contract; no code of the Gate or of the base host
reaches a hook at a host moment), so no level is reached in a real vault and no mark is written in one. `budget.tell`
is the entry of the pack's own work and nobody calls it by hand, so no test writes a mark through the base host. The
rules each sentence rests on are proved on the bench over the real store (`src/tests.rs`), and NOT as the gate's doors.

| # | Sentence (short) | State | Need | Bench test of the body's side |
|---|---|---|---|---|
| 1 | holds 30, 30, 30 of 100: marks at 50 and 80, `plan` once | NOT PASSED | G54, G84, BUDGET-N4 | `holds_of_thirty_thirty_thirty_mark_fifty_and_eighty_and_give_plan_once` |
| 2 | a hold given back tells nothing; a settle 40 to 96 tells `land` once and writes both marks | NOT PASSED | G54 | `a_hold_given_back_tells_nothing`, `one_settle_from_forty_to_ninety_six_gives_land_once_and_writes_every_mark` |
| 3 | a cap raised to 200: the levels tell again when passed anew; a new period starts with no marks | NOT PASSED | G54 | `a_raise_from_100_to_200_at_ninety_held_then_one_hold_to_170_tells_plan_anew`, `a_changed_cap_tells_the_levels_passed_anew_and_removes_no_mark`, `a_new_period_starts_with_no_marks_and_tells_again` |
| 4 | after a close and reopen nothing told again; a close before `budget.tell` runs, one telling later | NOT PASSED | G54, BUDGET-N4 | `two_moments_before_the_first_tell_runs_write_each_mark_once_and_give_the_words_twice` (it says what is NOT kept) |
| 5 | at 95 the payer has one notice that is no ask; a member reads no row of `budget.told` | NOT PASSED | G54, G84, BUDGET-N1 | none (a mark says the payer is OWED the notice) |
| 6 | an agent with no billing power reads its own line through `budget.left`, and no other | NOT PASSED | G151 | none (`budget.left` is not declared) |
| 7 | money leaving: an act is refused only by the cap; no verb declares money or changes a count | NOT PASSED | G54 | `no_verb_declares_money_and_no_key_is_risky_or_refuses_work` (the second half only) |
| 8 | after a line is closed and its rows erased, no row of `budget.told` names it | NOT PASSED | G54, BUDGET-N5 | none |

The text and the table above are of 2 Dec 2026, before the host moment fired (19 Dec). What the tests cover today:
- `src/tests.rs`: the declaration (only the core calls `budget.tell`, and it is the one power the pack asks), the words,
  the ladder as properties, and the body on the bench over the real store.
- `tests/budget_hit_from_line.rs`: the installed pack in a real vault. What a line spends writes the marks at 50, 80 and
  95 and gives `plan` and `land` once each, over a close, a reopen and ticks; a refused act writes no mark; under a
  raised cap `plan` is told anew.
- `tests/quoted_amount.rs` and `tests/seat_provider_limits_keep_the_owners_word.rs`: the policy of the signed limits.
- `tests/seat_signed_limits_enter_the_vault.rs`: the signed limits through the Gate and on a bench.

The pack's two door tests of `budget.tell` called by hand were retired as redundant on 23 Dec 2026, and the empty test
target they left is gone. That only the core calls the entry is held in `src/tests.rs`; the refusal is the Gate's own
(`gate.no_such_verb`), seen at the home host's door in `hosts/home/tests/seat_gpu_at_the_door.rs`. The door "an erase
leaves nothing" has no test in this pack (sentence 8, BUDGET-N5).

## Old lines

| Piece | Mark | Old file (lines) | New |
|---|---|---|---|
| Which level is newly passed | PORT | `crates/oneiron-model/src/llm/budget/ladders.rs` (110; and `percent_used` of `ledger.rs`) | `src/ladder.rs` 160, of which reading `budget.levels` about 60 |
| What an agent is shown of its line | PORT | `crates/oneiron/src/dreamer_wake/legibility.rs` (40) | nothing until G151 (the form and the verb `budget.left` were taken out: no code ended in them) |
| The words of the levels | COPY | `crates/oneiron-model/src/llm/budget/templates.rs` (54) | four files under `texts/`, word for word, and `lib.rs::texts` 12 |
| The declaration, the mark and the hook | REWRITE | none (the trial's `billing/src/ladder.rs` for `share_permille`, `rung_of`, `climb`) | `declaration.rs` 72, `body.rs` 120, `forms.rs` 112, the rest of `lib.rs` |

Lines of Rust, tests apart: 558 (204 old lines; the REWRITE has no old file). Over the old count: the declaration, the
keyed mark, the entry and the hook are new by design.

Rules of `ladders.rs` kept, each a property: the share is used plus reserved (spent plus held), saturating, over the
limit, whole percent rounded down, at most 100, a limit of zero is 100 (`the_share_is_the_old_percent_used`); a level
fires when the share is at or above it, and once (`a_level_fires_once`); lowest first
(`levels_fire_lowest_first_and_the_highest_words_are_given`); `Silent50` is fired and gives no words
(`a_quiet_level_is_marked_and_gives_no_words`); each row (here each line) owns its fired set (the key is the line).
Changed by the brief: two levels in one step give the higher one's words (the old queue gave both); the fired set is
kept for each cap of the line, so a changed cap starts with none (the trial's `climb` reset at a new cap). Dropped as
not this pack's: the global pool ladder before the row ladders and `row_horizon` (a line has one cap, Line's), the
template ids (`budget.plan.80` and the rest; the texts are files), the steering channel (the hook's note).

## The mark, and why nothing is deleted

A mark's key is the line, the period, THE CAP it was told under, then the level's share. The compare reads the marks
of the present cap and period only. Nothing is deleted when the cap changes: a body's plain delete does not travel, and
a deleted mark would come back from another machine. The same rows give the same state on every machine.
- A raise from 100 to 200 at 90 held tells nothing by itself (no moment fires for it); the next hold, to 170, tells
  `plan` anew. A small raise (100 to 105 at 96 held) tells every level at or under the new share once more at the next
  moment: under a new cap a level counts as passed anew.
- A cap set back to an earlier number finds that number's marks: nothing is told again in that period.
- OPEN: the marks of past periods and of earlier caps stay (levels by caps by periods by lines, for the life of the
  line). Removing them needs a delete that travels; until then they go only with an erase.
- OPEN (BUDGET-N5): a mark is written at the place of the act the hook ran after, and the compare reads the marks its
  view gives. A line whose work is held from two places needs its marks at the LINE's own place: until the moment is
  fired there, the second place does not see the first one's mark, gives the words again and cannot write its own.
- OPEN (sentence 8): that a LINE's erase takes its marks needs the line's row key in `BudgetHit` (BUDGET-N5): the mark's
  key then starts with it and the kind says it goes with the line's kind (`KindDecl::goes_with`), or names the line's
  row as its source. The same for a mark that goes with its payer (the erase half of BUDGET-N1): the payer's id is
  not in the moment's args.

- NOT USED, and no storage waits for it: a row with its source put in ONE batch (`put_table_row_in_batch`). No row
  of this pack has a source put in its own batch: the one source a mark would name is its line's row, which stands
  before the act (BUDGET-N5 asks for its key). A page of Memory's rows after a key (`read_rows_after`) is not used
  either: the pack reads its own table through the view, by the prefix of one line, period and cap.

## Choices
- CHOICE[cap-in-mark]: the brief says a mark holds "no amount"; its key names the cap it was told under, so that a hold
  given back tells nothing (sentence 2) and a raised cap tells again (sentence 3). Only the cap; no held, no spent.
- CHOICE[payer-told], CHOICE[digest-words]: as the brief rules. The owner's digest and the resume preamble are files.
- `budget.tell` is the entry of the pack's one kind of work (`WorkDecl`), `Callers::CoreOnly`: the hook enqueues a
  piece, the core runs it once as the pack's own act at the place of the act the hook ran after. It checks the bytes
  it is handed all the same (a share over 100, an order or a repeat, more than 101 levels, a line's key over 256
  bytes refuse `budget.input_unreadable`; the two ceilings keep a loop and a key short and are no policy).
- Its class is `checkin.class.standing_grant_work` and its undo `Unstated`, NOT the brief's reversible work and
  one-way: the contract asks that class of a work's entry, and a one-way entry is not covered by the pack's standing
  Grant (it would ask a person at every telling; the brief's G10). It writes marks and sends nothing. When the payer's
  notice has a form (G84), the undo is to be looked at again.
- A mark says what is true: `agent_told` only for the level whose words the hook gave (of two passed in one step, the
  higher one); `payer_owed` for a level that tells the payer: no notice exists yet (G84), and no mark says he was told.
- The receipt of a telling that writes a mark ends in `budget.land` or `budget.plan` (the words given) or
  `budget.told` (marks with no words); a piece that writes nothing ends in no word. Proved on the body's answer on the
  bench; a stored receipt needs the entry run by the core (G54).
- The Grant the pack asks names `budget.tell` alone: the view serves the body its own table, and the install takes it.
- NOT DECLARED, by the guide over the brief ("declare nothing that no code ends in, reads or writes"): the read
  `budget.left` and its forms (the core gives a body no read of the line an act is paid on, G151); the key
  `budget.show` (BUDGET-N3). Each comes back with the core's change that gives it a reader.
- A level with a word other than `plan` or `land` marks and gives no words (no file of that word).
- `budget.levels` that is empty or cannot be read (not a list; an entry that is not a whole percent 0 to 100 with a
  word and `nobody`, `agent` or `agent_and_payer`; two entries at one share) reads as the default's last level alone:
  the payer is still owed his notice at 95. OPEN (BUDGET-N5): a list that reads well at a PERSON's place still moves
  or ends the payer's level for that person's work; the payer's level should be read at the line's own place, which a
  hook cannot read.
- OPEN (BUDGET-N4): the words are given by the hook at each moment until the entry has written the mark, which is at
  the tick after the act. Two holds before that tick are both given `plan`. "Once" needs the mark in the commit of
  the act that passed the level.

## What stays after an erase
Nothing of content: a row of `budget.told` holds a moment and two flags under a key of the line, period, cap and
level. The line's key is an id. By the Gate's rule for a pack's own table the core's erase reaches a mark and the
core's plain delete does not (`gate.row_of_a_packs_kind`); the pack offers no verb that removes a mark. No mark can be
written in a real vault today, so neither is proved at a door (sentence 8, above).

## Not done
- Every sentence of the gate (above). - `budget.left` (G151). - `budget.show` (BUDGET-N3). - The payer's notice (G84).
- Levels for each line (G88). - The marks of past periods and caps removed (a delete that travels).
- The stand-in `NoCalls` of the bench is written in this pack as in `pack-notes`: one for the test set-up's owner.

## Names other packs lean on
None lean on it, and it offers no read verb: no row of `budget.told` is for another pack. The hook reads `BudgetHit`'s
args as `{ line: bytes, period: u64, held: u64, spent: u64, cap: u64 }` until the core gives the form (G54).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **cash leaves**: A matching time-price ceiling denies an unpriced amount charge. Guard: `tests/quoted_amount.rs::a_matching_time_price_ceiling_denies_an_unpriced_amount_charge`. Break: in `src/policy.rs`, `within`, `Self::Amount(_) => Ok(false),` becomes `Self::Amount(_) => Ok(true),`.

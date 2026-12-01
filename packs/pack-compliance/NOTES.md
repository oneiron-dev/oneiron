# compliance: notes of the first build

- Lines of Rust: 1,535 of code (`src/` without `src/tests.rs`), 608 of tests (`src/tests.rs` and `tests/compliance/`).
- `cargo check -p pack-compliance` after a one-line edit: 0.64 to 0.94 s; `cargo test -p pack-compliance`: 3.3 to 4.3 s
  (28 tests), `tools/crate_seconds.sh pack-compliance` three times on the builders' machine while other builds ran.
- Files: `seed_v1.json` (the 31 rows, 26 KB) and `PACK.md`, both declared files of the pack.

## What it is

Rows of outreach law (`compliance.rule`) and the judgement of a send against them (`compliance.judge`). The rows of
the receiver's place, of its parents and of the channel all bind, so the strictest wins (COMP-I1); a stale or failing
row asks and never passes in silence (COMP-I3). A change of the rows is ordered field by field: only a tightening
or a refresh passes `compliance.rules.tighten` (COMP-I2); anything else goes through `compliance.rules.loosen`,
whose class (`checkin.class.widen_others_grant`) asks an Owner, and which is in no role's preset. The pack sends
nothing, holds no login and writes no Grant; its pass is no approval (COMP-I4).

Choices built and marked in the code: `CHOICE[COMP-Q1]` (a pack of its own), `CHOICE[COMP-1]` (who is bound: a
receiver a pack marked as worked), `CHOICE[COMP-2]` (a stale row asks), `CHOICE[COMP-3]` (the rows are a kind).
`CHOICE[COMP-5]` (a publisher's update of the rows is an upgrade of the pack) needs no code: the seed is a file of
the pack. COMP-I5 (no governed send on a machine where the hook cannot run) cannot be shown on one machine and
waits for G43.

## The gate (pack brief, section 6)

| # | Sentence | State | Test or need |
| --- | --- | --- | --- |
| 1 | 31 seed rows, today's verdicts, each deciding row named | PASSED | `with_the_31_seed_rows_in_the_vault_judge_gives_todays_verdicts_for_place_basis_and_strictest_wins_and_names_each_row_that_decided` |
| 2 | a governed send with no basis is held; an unmarked one goes on | NOT PASSED | G79, G87, G91, LEAD-CLAIM-READ (the outcomes alone: `the_hook_goes_on_with_no_note_when_no_receiver_is_governed_and_asks_naming_each_failed_row_when_one_fails`) |
| 3 | looser via tighten refused; via loosen only after the Owner's yes; tighter at once | PART | `a_looser_row_through_tighten_is_refused_a_tighter_row_lands_at_once_and_a_looser_row_is_in_force_only_after_the_owners_loosen`; a loosen HELD for the Owner is not shown: only a person under a Grant naming `compliance.rules.loosen` would be held, and no test gives a Grant by hand |
| 4 | a stale row makes the hook ask; after verify the send passes | NOT PASSED | G79, G87, LEAD-CLAIM-READ for the hook; the judge's half: `a_row_older_than_compliance_verified_max_age_secs_makes_judge_ask_and_after_rules_verify_the_same_judgement_passes` |
| 5 | a held send survives close, reopen, tick; judged by the newer row | NOT PASSED | G79, G91, LEAD-CLAIM-READ |
| 6 | unknown place judged by `compliance.strict_place` | PASSED | `a_receiver_of_unknown_place_is_judged_by_the_rows_of_compliance_strict_place_not_refused` |
| 7 | a second reader reads no governed, basis or place claim | NOT PASSED | G87, LEAD-CLAIM-READ (a claim's subject must be an entity the act is shown: `memory.source_not_shown` for any id a test can make) |
| 8 | erase a contact or an evidence row: the claims go | NOT PASSED | G87, LEAD-CLAIM-READ |
| 9 | the losses: none of the four; no send, spend, login or Grant | PASSED | `the_losses_the_declaration_names_no_effect_that_sends_or_spends_no_login_and_no_grant` (on the declaration every vault test installs) |

The four every pack owes: `installed_with_the_cores_verb_its_verbs_answer_with_no_step_by_hand`,
`closed_reopened_and_ticked_the_rows_and_verdicts_are_the_same_once`,
`a_reader_at_another_place_sees_no_row_of_this_place_and_a_person_without_the_power_is_refused`,
`an_erase_of_a_rule_row_with_the_pack_switched_off_leaves_no_row_that_holds_its_words`.

## From the old code (paths in the old repository)

| Piece | Mark | Old lines | New |
| --- | --- | --- | --- |
| the evaluator: `gate/dispatch_compliance/evaluate.rs` 410, `rules.rs` 184, `observations.rs` 43, `mod.rs` 48, the wire's `rules.rs` 99 | PORT | 784 | `src/judge.rs`, the row forms in `src/forms.rs` |
| the lawful-basis clauses as data: the clauses file of `gate/dispatch_compliance/` 213 | PORT | 213 | `src/judge.rs` (`holds`, `implies`, `shape_defect`) |
| the direction test: `campaign/compliance/amend_semantics.rs` 211, `amendment.rs` 21, `contracts.rs` 35 | PORT | 267 | `src/direction.rs` |
| seed loading, validation, coverage: `campaign/compliance/pack_store.rs` 186, `codec.rs` 156 | PORT | 342 | `src/seed.rs`, `compliance.coverage` in `src/body.rs` |
| the declaration and keys: `campaign/compliance/mod.rs` 99, `setting_keys.rs` 78 and four small files 53 | REWRITE | 230 | `src/lib.rs`, `src/declaration.rs` |
| who is bound and the facts of a send: `campaign/compliance/hydrate.rs` 489 | REWRITE | 489 | the four claim verbs; the reading back waits (G79, G87, LEAD-CLAIM-READ) |
| the pending proposal and its doors: `amend.rs` 275, `doors.rs` 557 | DROP | 832 | the Gate's held act; `compliance.rules.loosen`'s class |

The rules kept, as ported: every matching row of the place, its parents and the channel binds; the disposition
row `none` is not a requirement; an unknown place, one below `compliance.place.floor` and one no row names all go to
the strict place; a place with no lawful-basis row for the channel asks (with no row at all, none is named); the
newest place observation wins, then the token (and, new, the less sure of two at one moment, so the order handed in
never decides); a per mille over 1000 is no confidence (the old fraction outside 0..=1); a row verified after now is
stale; a row with a requirement as data is checked against it alone, else a conditional row asks for its evidence,
and a conditional row with no evidence asks; a known prohibited list source is a violation, an unknown one asks;
the order of the reasons is the old order (stale rows, the uncovered lane, then each row in key order); the
direction test compares rows by identity, lanes by place and channel (plus one channel no row names), a new place
is a loosening, a lane newly covered is a loosening, a reworded requirement is unordered, a narrower requirement
that provably admits fewer sends is stricter; validation refuses blanks, a zero date or version, a requirement on
another kind of row, empty branches and empty or blank legal forms, two rows of one identity, no `none` row, a
strict place with no rows, and a conditional row with no evidence; verify refuses no rows, a zero or future date, a
row named twice, a row not in force and a stale `expected_version`, and it writes the checked source with the date.

Changed in the port, and why:
- The pack-wide dials are Settings now (`compliance.strict_place`, `.place.floor`, `.verified_max_age_secs`,
  `.complaint_pause_ppm`, `.contact_without_recorded_objection`), with today's values from the seed; the core orders
  their changes by their compare rules, so the direction test no longer reads them. The old range check of the
  complaint threshold (at most a million per million) is NOT carried: a key declares no range today.
- The pack-wide list of prohibited list sources and the per-place evidence bindings are carried by each row they
  govern (`prohibited_list_sources`, `exemption_evidence`), set from the seed's lists at loading (the FIRST binding
  of a place, as the old code read it). The direction test orders them per row: a source added is stricter, one
  taken away or a changed evidence cannot be ordered.
- `compliance.rule` is a table of the pack's own (the brief said a Record): a row is replaced whole by its identity,
  and holds published law text, no person's words. Its key is the id of the Scope place it was put at and its
  identity; rows of wider places bind too, and a row of a wider place is changed at that place.
- While no row is stored at the place or above, the shipped seed is in force (the old rule: "the seed is the active
  pack only while the vault holds none"); the first change stores the whole seed with it. G93 lands it at install.
- Every stored row in force is expected at its version in the batch of a change: a change made in between makes
  the batch stale and the Gate refuses it.
- The word the workspace's rules ban is spelt "lawful basis" in every name; the seed's keys follow
  (`lawful_basis`, `basis_requirement`). Nine law texts of the seed quote it as their sources do: kept verbatim, and
  the lint names them (a line for the lead).

## The hook, and what it reads (frozen for `mail`, `channels` and `crm`)

- `compliance.before_send`, Before `mail.message.send` (by name; G33 binds it to every send). `channels.send` is
  NOT in the selector yet: a hook that names a verb no pack of the build declares refuses the build
  (`pack.unknown_reference`); it joins when `channels` lands (`// NAMES[channels]`).
- It reads the send's frame (`ActInput`: the recipients, Bcc included). Once the core hands it the receivers the
  Gate resolved (G79): for each receiver a `compliance.governed` claim; for a governed one its `compliance.place`
  claims (`PlaceValue`), its `compliance.basis` claim for the channel (`BasisValue`), and the sender's facts
  (`SenderFacts`: identity, postal address, way out, commercial marking). A send whose receivers no pack marked
  goes on with no ask and no note. A failing or stale row gives ONE ask naming each row (`before_send`).
- Today no receiver is known to be governed (G79, G87, LEAD-CLAIM-READ), so the hook goes on; a frame that does
  not read asks.
- The send verbs need declare nothing for it. `crm` marks whom it works with `compliance.governed.mark`
  (`worked_by: "crm"`) and reads `compliance.complaint_pause_ppm`.

## The names others lean on

See `src/lib.rs` (every name) and `src/forms.rs` (every form): the verbs `compliance.judge` (`JudgeArgs` to
`Verdicts`), `compliance.rules.read`, `compliance.coverage`, `compliance.rules.tighten`, `.loosen` (`RulesChange` to
`Changed`), `compliance.rules.verify` (`VerifyArgs` of `RowVerification` to `Verified`), `compliance.governed.mark` (`MarkArgs`),
`.unmark` (`UnmarkArgs`: the subject and the claim `mark` answered), `compliance.basis.put` (`BasisArgs`), `compliance.place.observe` (`PlaceArgs`), each to
`Claimed`; the Grant the pack asks for itself: `memory.read` and `memory.write` (for `unmark`'s inner call); the claim kinds `compliance.governed`, `compliance.basis`, `compliance.place` with JSON values
`GovernedValue`, `BasisValue`, `PlaceValue`; the key `compliance.complaint_pause_ppm`.

## What stays after an erase

An erase of a rule row takes its words (proved by a scan of every stored row). The claims are Memory's and go with
their subject and sources by Memory's rules (G87 for a contact). The pack keeps no other row.

## Not done, and why

- The hook's judgement of governed receivers: G79, G87, LEAD-CLAIM-READ; its ask as the Gate's wait: G91.
- The claim verbs are built and not proved in a vault: a claim's subject must be an entity the act is shown, and
  no person's entity can be made in a test of this pack (G87). `governed.unmark` withdraws the claim `mark` answered
  with Memory's own verb `memory.withdraw_claim`, called inside its act (held, the act waits on it); that verb's
  input form is not in the contract, so the pack writes the pair (subject, claim) by position (COMP-CC1).
- A loosen held for the Owner (a grantee's call) is not shown: no test gives a Grant by hand.
- A row put at a narrower place beside a wider row of one identity is refused; no verb removes a row (the Owner
  removes one with Memory's delete or erase by key).
- No outside service: the pack has no wire and no stand-in.

# pack-egress-policy: notes of the first build and of mend runs 2, 3 and 4

`cargo check -p pack-egress-policy` after a one-line edit: 0.26 s; `cargo test -p pack-egress-policy`: 3.89 s (23
tests: 16 of the pure parts, 7 through the base host in one binary). Lines of Rust: 1,531, of which tests 730 and code
801 (`tools/check_budget.py`). Measured with `tools/crate_seconds.sh pack-egress-policy` on the builders' machine while
other builds ran (mend run 4).

The pack `egress`: the owner's own rules where content leaves the vault. It ships no rule; with no rule in force
nothing runs. A verdict only narrows. Built from the brief of the pack (`egress-policy`) and the design's chapter on
egress policy; old paths below are of the old engine repository.

## What is guarded, in plain words

- Until G33 a send is NOT judged for its content by the hook: `mail.message.send` carries three ids, and a hook is
  handed no text and can make no call to read the draft.
- So, before a send, the hook answers by what the Owner put in force at the act's place. Nothing in force, `egress.on`
  off, or the send's class out of `egress.reach`: the send goes, no note, and no pattern is compiled (on and reach are
  read first). Otherwise no pattern is a hit on a send (no words), and until G33 FOUR actions of a `decide` pattern
  (stop, hold, write_again, route_to_help) and a rule whose `when_not_judged` is `hold` keep EVERY send at their place
  back: the send is refused (the hook's skip, `gate.skipped_by_hook`), and the refusal names the entry that stands (of
  several the strictest), its key (`egress.patterns` or `egress.rules`), and says that the send was not judged (it
  fails closed only where the Owner put such an entry in force; a hold is a skip, not an ask, until G68). A `decide`
  pattern that warns, an `escalate` pattern and a rule whose `when_not_judged` is `deliver` add a note on the act that
  names them, and the send goes; a `log` pattern does nothing. No row of `egress.help` is written for a send: there are
  no words and nobody judged it.
- `egress.judge`, called by a pack that hands the text (a `voice` before it speaks), judges patterns fully; rules are
  not judged (G9) and go by their `when_not_judged`.
- Handed no key of the pack (or `egress.on` without both lists), the verb and the hook refuse
  `egress.rules_not_handed`: never judged as "no rule".

## The gate, sentence by sentence (the brief, section 6)

| # | Sentence | State | Test or need |
| --- | --- | --- | --- |
| 1 | With no rule in force a send of `mail` goes out and no receipt shows a call of the typed decision | PASSED as far as it goes: one send counted at the service, no receipt of the typed decision; that the hook was asked is proved by the doors' test (a delivering rule's note). That a send which matches no rule leaves is NOT PASSED with G33 | `with_no_rule_in_force_a_send_of_mail_is_counted_once_at_the_service_and_no_receipt_shows_a_call_of_the_typed_decision`, `the_hook_lets_a_send_go_with_nothing_in_force_notes_a_warning_or_a_delivering_rule_and_refuses_on_any_other_decide_pattern_or_a_holding_rule` |
| 2 | With one rule that holds, a send appears once on the owner's list of asks; a yes sends it once; the receipt carries `egress.held` | NOT PASSED | G68 (a hook's ask is `gate.not_built`: the hook refuses with a skip that names the rule, 0 sends, proved by the doors' test), G9 |
| 3 | A send the rule stops leaves a refusal whose reason names the rule; no text of the send in any row or kept answer | PART | A `decide` stop pattern in force: 0 sends, the refusal names the pattern and its key (the doors' test); that a send which does NOT match leaves is NOT PASSED with G33 (every send at that place is refused). The second half for the verb: `installed_with_no_step_by_hand_an_owners_pattern_stops_a_text_and_no_text_judged_is_in_any_stored_row` (a scan of every stored row) |
| 4 | A send held before a close is still held after a reopen and goes out once on the owner's yes | NOT PASSED | G68 |
| 5 | With the scorer down the receipt ends in `egress.not_judged`; delivered, or held where its rule says hold | PART | G9 (no scorer). On a send: a rule with `deliver` goes with the note `egress.not_judged; not judged: <name>` (one send), with `hold` it is refused naming the rule (0 sends): the doors' test. The verb's receipt ends in its verdict's word (`Answer::ending_in`): an unjudged rule's receipt ends in `egress.not_judged` (`installed_with_no_step_by_hand_an_owners_pattern_stops_a_text_and_no_text_judged_is_in_any_stored_row`) |
| 6 | A rule with the tier "concern" stops a message: `egress.help` is committed with that tier and the refusal; a member neither Owner nor the person concerned reads no such row | NOT PASSED for a send | G177 (no enqueue with a stop), G33. The verb writes the row and a member without the power of `egress.help.read` is refused: `a_route_to_help_writes_one_row_of_egress_help_with_its_tier_that_stays_once_over_a_reopen_and_goes_with_the_erase_of_its_source`. "The person concerned reads their own row": NOT PASSED with G95; a hearing pack's read through the verb: NOT PASSED with EGRESS-CR-4 |
| 7 | An erase of the judged act removes its row of `egress.help` | NOT PASSED for a send | G177. For the verb: the erase of the row the text came from takes the help row (the same test) |
| 8 | A member, and the agent whose send a rule holds, cannot empty `egress.rules`, set `egress.on` to false or narrow `egress.reach`; an Owner can, and the change is a row in the list of changes | PASSED | `a_member_cannot_empty_the_rules_set_the_guard_off_or_narrow_its_reach_and_an_owner_can_and_the_change_is_a_row_in_the_list_of_changes`: a member and an agent (`let_in_agent`), each holding `setting.set`, are refused `setting.risky_needs_owner` naming each key; the Owner's changes of all four keys are each found in `setting.change` |
| 9 | A paid rung of the typed decision is held inside `model-routing`; at its cap the rule reads `egress.not_judged`; no verb of this pack declares money | NOT PASSED | G9. No verb of this pack declares money (the declaration) |

What every pack owes (the guide, part 6): installed and used with no step by hand (sentence 3's test); close, reopen
and tick with the same result once, a second reader in the same place without the power and at another place with it,
and an erase with the body switched off (the route-to-help test).

## What is built, and how

- `egress.judge` (verb): a text in, a verdict out (`Verdict`: a word, the rule that stands, deliver or not, the patterns
  matched, the rules not judged, the help row). Reads the keys from its own act. A route to help REQUIRES the row the
  text came from (`JudgeArgs::about`; else refused `egress.source_required`) and an act for a person (or an agent; else
  refused `egress.no_person_concerned`), and writes one row of `egress.help` at the act's place, naming that row as its
  source: taken by its erase. Its answer is not kept (`answer_not_kept`); it holds no text.
- `egress.help.read` (verb, a read): the rows of `egress.help` as stored, asked by the row's key or by the judged row
  (`HelpReadArgs { key }`, answered `Vec<HelpRow>`), cut to the call's place; a row out of reach is answered as not
  there. In no role preset: the power is the Owner's until he gives it; a hearing pack asks it in its own Grant (and
  reads no row through it until EGRESS-CR-4: the reader rule gives the row only to readers of its source).
  The packs that hear the kind are told its key. No other verb answers a help row or its tier.
- `egress.before_send` (hook): before `mail.message.send` and `channels.send`, each by its exact name (a send of a
  pack that is not installed waits: shared core page 13, line 4; the install's answer names `channels.send` as waiting,
by `egress.before_send`: `the_install_beside_mail_alone_is_taken_and_names_the_send_of_channels_as_waiting_for_its_pack`).
  Blocking (it declares Skip), with Continue and AddNote; it asks `run_before(&VERB)` for each send and no power of the
  sends themselves (page 13, line 2). What it answers: "What is guarded", above.
- The pure verdict (`verdict.rs`), the reader of the owner's values (`rules.rs`): see the table of old lines.
- Not declared, on purpose, until G177 and G9 (a declaration is true): the hook after the send (`egress.after_send`),
  the verb `egress.route` and its work (a hook may enqueue only after the verb), the keys `egress.rows_per_question` and
  `egress.option_max_bytes` (read only by the scorer's question). `egress.judge` declares the effect
  `egress.help_rows`: true, it writes the row.

## The table of old lines

| Piece (the brief, section 3) | New | Lines | Old lines it stands for |
| --- | --- | --- | --- |
| A verdict from the rules (PORT) | `src/verdict.rs` | 116 | `crates/oneiron/src/policy_model/decide.rs` 749 (the ladder and strictest-wins; the scorer's lease and backend are G9) |
| Patterns first, then the scorer (PORT) | `src/verdict.rs`, `src/rules.rs` | (above), 178 | `crates/oneiron/src/policy_model/classify.rs` 609; `crates/oneiron-policy-vocabulary/src/policy_model/pattern.rs` 298 (its checks, its roles) |
| Acting on a verdict, the read of a help row (PORT) | `src/body.rs` | 194 | `crates/oneiron/src/policy_model/enforce.rs` 669 (deliver or nothing; the ledger, notice rows and the direct call to the trusted contact are replaced) |
| The verdict as a value (PORT) | `src/forms.rs` | 114 | `crates/oneiron/src/policy_model/verdict.rs` 400 (decision and category; confidence comes with the scorer, G9) |
| The form of the question (PORT) | not started | 0 | `crates/oneiron/src/policy_model/prompt.rs` 433 (G9; only `decision_severity` is ported, into `Action::strictness`) |
| The declaration, the hook, the route to help (REWRITE) | `src/declaration.rs`, `src/lib.rs` | 76, 127 | cases of `doors.rs` 286, `in_force.rs` 229 |
| Total | | 805 | 2,860 of the brief's rows (3,158 with `pattern.rs`) |

Every rule of the old files kept, and where: the ladder allow 0, warn 1, reword 2, route to help 3, block 4, hold 5
(`Action::strictness`); a later rule replaces only when strictly stricter, so of equals the first written stands
(property `the_strictest_stands_and_the_first_written_of_equals`); a `decide` hit is the verdict and spares the scorer,
`escalate` (the default) asks it, `log` records only; FIX 10033's kin (the old fix, `classify.rs`'s stateless owner
classification: an ordinary hold or block is never turned into an allow while the policy moves; here, as the rules
move by an added entry, property `no_entry_added_beside_the_others_loosens_the_verdict`: its one exemption is a first decide hit on a judged text,
which spares the scorer as old `owner_pattern_only_pass` does; on a send nothing is a hit and the property holds with no
exemption); FIX 8774, a set never refused for how many it carries (property
`every_entry_is_read_however_many`); the name's checks (not blank, ASCII letters, digits, `_`, `-`, `.`, unique) and the
expression's (not blank, compiles), each no longer than the Owner sets with `egress.name_max_bytes` and
`egress.pattern_max_bytes`; an unknown role or action fails closed (`egress.rule_unreadable` naming the key); off,
nothing runs; on with no rule, nothing runs. The scorer's fixes (7803, 1202, 1203, 10034) wait for G9. "Rule order"
is the order of the value in force: a list key's meet is a set in canonical order, so the same rows give the same order.

The regular expressions are read with the `regex` crate. The old code used it for these same patterns
(`crates/oneiron-policy-vocabulary/src/policy_model/pattern.rs`: `regex::Regex`, compiled once per rule and tried with
`is_match`; the old workspace named `regex = "1"`), at 1.13.1 in the old repository's lock file (commit 72581153d85).
The pack pins `=1.13.1` in its own manifest; the workspace's lock file already held it. Its first build, measured with
`cargo check -p regex` into an empty target folder on the build host with 4 jobs: 4.98 s (regex-syntax, memchr,
aho-corasick, regex-automata, regex).

The bounds of a name (64 bytes) and of an expression (512 bytes) were constants in the old code
(`POLICY_PATTERN_ID_MAX_LEN`, `POLICY_PATTERN_MAX_LEN` in `pattern.rs`). They are the NORMAL keys
`egress.name_max_bytes` and `egress.pattern_max_bytes`, and neither is set: a rule is as long as the Owner wrote it.
Set below a standing rule's length, every judgement is refused `egress.rule_unreadable`: it fails closed. What an
expression may compile to is the `regex` crate's own bound (10 MiB), which keeps a hostile one from the memory.

Lines kept on purpose, each from the second reading of the first build:
- THE ORDER OF `decide` HITS CHANGED. Old `pattern.rs` (the evaluation over the compiled rules) lets the FIRST written
  `decide` hit act: a later hit replaces it only for a stricter role, never for a stricter action. Here the strictest
  ACTION of all `decide` hits stands, and of equals the first written (`verdict.rs`, `stricter`): stricter than the old
  code, and what the brief's first PORT row asks.
- THE HOOK DOES NOT READ ITS INPUT FRAME. The hook is handed the verb's input frame (`HookPoint::args`) and reads none
  of it. G33 holds for a send whose input is an id (`mail.message.send` takes the draft's id: the text the send will
  show is not in the frame); it does not hold for a verb whose input carries the text itself (`channels.send`, when it
  lands, by its published names). Reading such a frame waits for that pack.
- THE RULE'S UNUSED FIELDS. `Rule::rule` (the rule in words), `Rule::person` and `Rule::why` are read and checked
  (`rules.rs`) and used by nothing: the rule in words and its why go to the scorer (G9); the person a hold asks first
  is G168. They stay read, so that a value the Owner writes today is refused today when it does not read.
- THE POWER IT ASKS. `run_before(&VERB)` for each send it judges, and no power of the sends themselves (mend run 3;
  the declaration test asserts the exact set).
- `Tier` (`forms.rs`) is this pack's form of the tier of a route to help; `trusted-contact` reads it from `egress.help`
  by this form and builds no second type for it (a NAMES line for the lead).

## What stays after an erase, and why

Nothing of this pack's holds content. A row of `egress.help` holds the judged act's id, the rule's name, the tier and
the person's id; it names the row the text came from as its source, so that row's erase takes it (proved with the body
switched off). The text a caller hands `egress.judge` is in no stored row before or after (proved by a scan of every
stored row, which sees the draft's words where they are). The owner's rules stay in his Settings and his signed acts:
they are his, not the judged content.

## What is NOT done, each with its reason

- The hook judges no send for its content: G33 (not handed the content). What it refuses meanwhile: "What is guarded", above.
- A hold through a hook: G68 (`gate.not_built`; the hook refuses with a skip that names the rule); a route to help from
  the hook: G177; a hold that asks a named person first: G168; a warning as a notice to a person: G84.
- The scorer: G9 (`checkin.decide`); the question's form waits for it (the published `TypedQuestion` carries no text).
- "The person concerned reads their own row": G95 (a verb free for the subject a row names does not exist yet). The
  kind is declared `ReadersOfSources`.
- A second pack that asked the power of `egress.help.read` reads NO row by a nested call: the call is done, but the
  kind is read by `ReadersOfSources` and the pack reads no source row, so its view is given none (EGRESS-CR-4, pinned
  "today" by `a_second_pack_that_asked_the_power_of_egress_help_read_is_answered_no_help_row_by_a_nested_call_today`).
- The tests reach mail's harness by `#[path]` into another pack's folder (the lead's ruling says not): mail's harness
  as a library is a need of the test set-up (a line in the lead's file); a copy would pass 40 lines.

## The names others lean on

`egress.judge` with `JudgeArgs { text, about }` and `Verdict { word, rule, deliver, matched, not_judged, help }`;
`egress.help.read` with `HelpReadArgs { key }` and `Vec<HelpRow>`; the words `egress.passed`, `.warned`,
`.write_again`, `.route_to_help`, `.stopped`, `.held`, `.not_judged`, and its refusals `egress.rule_unreadable`,
`.text_too_long`, `.no_such_entry`, `.rules_not_handed`, `.source_required`, `.no_person_concerned`; the kind
`egress.help` (`HelpRow { act, rule, tier, person }`, `Tier { Concern, Imminent }`, key `RowKey::by_id(egress.help,
<act>)`, stored by name); the keys `egress.on`, `egress.rules`, `egress.patterns`, `egress.reach` (RISKY) and the form of
one entry (`src/rules.rs`, its header). `JudgeArgs`, `Verdict`, `HelpRow`, `Tier` and the kind's name are written once, in
the crate `forms-egress-policy`, where a field or a case is added at the end and the bytes from before stay in
`kept_bytes.tsv`. A `voice` that calls `egress.judge` asks its power in its own Grant; the verb's
undo is one-way, so a call that is not the Owner's may be held.

## Points (`id | kind | weight | one line`)

eg-1 | CONTRACT-GAP | heavy | G33: a hook is handed no text of a send; a decide pattern that does not warn, or a rule that holds, refuses every send at its place.
eg-3 | SILENT | light | The tests use the mail pack's own harness by path (`tests/egress/main.rs`), not a copy: a change there reaches these tests (need of the test set-up filed with the lead).
eg-4 | SILENT | light | Two rules of one name at a parent and a child place meet as two entries and the set is refused (`egress.rule_unreadable`): fails closed.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: egress.help.read answers only help rows at or inside the call's place; a row out of reach reads as not there. Guard: `tests::a_help_row_out_of_reach_of_the_calls_place_reads_as_not_there`. Break: in `src/body.rs`, `help_read`, `.filter(|row| row.place.is_inside(&cx.place))` becomes `.filter(|row| true || row.place.is_inside(&cx.place))`.

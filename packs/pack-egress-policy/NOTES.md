# pack-egress-policy: notes of the first build and of mend run 2

`cargo check -p pack-egress-policy` after a one-line edit: 0.38 s; `cargo test -p pack-egress-policy`: 3.16 s (19
tests: 15 of the pure parts, 4 through the base host in one binary). Lines of Rust: 1,212, of which tests 492 and code
720 (`tools/check_budget.py`; the table below counts files with `wc -l` as of the first build). Measured with
`tools/crate_seconds.sh pack-egress-policy` on the builders' machine while other builds ran (mend run 2; the first
build measured 0.23 to 0.25 s and 2.5 to 3.0 s for 18 tests).

The pack `egress`: the owner's own rules where content leaves the vault. It ships no rule; with no rule in force
nothing runs. A verdict only narrows. Built from the brief of the pack (`egress-policy`) and the design's chapter on
egress policy; old paths below are of the old engine repository.

## The gate, sentence by sentence (the brief, section 6)

| # | Sentence | State | Test or need |
| --- | --- | --- | --- |
| 1 | With no rule in force a send of `mail` goes out and no receipt shows a call of the typed decision | PASSED | `with_no_rule_in_force_a_send_of_mail_goes_out_and_no_receipt_shows_a_call_of_the_typed_decision` |
| 2 | With one rule that holds, a send appears once on the owner's list of asks; a yes sends it once; the receipt carries `egress.held` | NOT PASSED | EGRESS-CR-1 (the hook does not see its rules), G68 (a hook's ask is `gate.not_built`), G33 |
| 3 | A send the rule stops leaves a refusal whose reason names the rule; no text of the send in any row or kept answer | NOT PASSED (first half) | EGRESS-CR-1, G33. The second half holds for the verb: `installed_with_no_step_by_hand_an_owners_pattern_stops_a_text_and_no_text_judged_is_in_any_stored_row` (a scan of every stored row) |
| 4 | A send held before a close is still held after a reopen and goes out once on the owner's yes | NOT PASSED | EGRESS-CR-1, G68 |
| 5 | With the scorer down the receipt ends in `egress.not_judged`; delivered, or held where its rule says hold | NOT PASSED | G9 (no scorer: every rule is not judged, which the verb proves in the test of sentence 3's second half), EGRESS-CR-1 for the send, and the receipt's end word (core page 06, coming) |
| 6 | A rule with the tier "concern" stops a message: `egress.help` is committed with that tier and the refusal; a member neither Owner nor the person concerned reads no such row | NOT PASSED | G177 (no enqueue with a stop), G95 (Owner and person concerned), EGRESS-CR-1. The verb writes the row: `a_route_to_help_writes_one_row_of_egress_help_with_its_tier_that_stays_once_over_a_reopen_and_goes_with_the_erase_of_its_source` |
| 7 | An erase of the judged act removes its row of `egress.help` | NOT PASSED for a send | G177. For the verb: the erase of the row the text came from takes the help row (the same test) |
| 8 | A member, and the agent whose send a rule holds, cannot empty `egress.rules`, set `egress.on` to false or narrow `egress.reach`; an Owner can, and the change is a row in the list of changes | PASSED for a member | `a_member_cannot_empty_the_rules_set_the_guard_off_or_narrow_its_reach_and_an_owner_can_and_the_change_is_a_row_in_the_list_of_changes` (the member holds `setting.set`: a normal key's change is admitted and held; each risky key is refused `setting.risky_needs_owner` naming it). An agent person is not tried: the set-up lets in humans |
| 9 | A paid rung of the typed decision is held inside `model-routing`; at its cap the rule reads `egress.not_judged`; no verb of this pack declares money | NOT PASSED | G9. No verb of this pack declares money (the declaration) |

What every pack owes (the guide, part 6): installed and used with no step by hand (sentence 3's test); close, reopen
and tick with the same result once, a second reader in the same place without the power and at another place with it,
and an erase with the body switched off (the route-to-help test).

## What is built, and how

- `egress.judge` (verb): a text in, a verdict out (`Verdict`: a word, the rule that stands, deliver or not, the patterns
  matched, the rules not judged, the help row). Reads the four keys from its own act. A route to help writes one row of
  `egress.help` at the act's place, naming the row the text came from (`JudgeArgs::about`) as its source: read by the
  Owner and those who may read that row, taken by its erase. Its answer is not kept (`answer_not_kept`); it holds no text.
- `egress.before_send` (hook): before `mail.message.send` and `channels.send`, selected by prefix (EGRESS-CR-2; the
  brief's `CHOICE[reach-by-name]`). Blocking (it declares Skip and Ask). Today it is handed the Settings of the verb's
  pack, not its own (EGRESS-CR-1): it notes `egress.not_judged: the hook was not handed the keys of egress; no rule was
  read` on the act and the send goes on. Written against its own keys, so that it judges when the core hands them:
  switched off or the class out of `egress.reach`, it lets the send go; else a stop, write again or route to help is a
  Skip whose reason names the rule and `egress.rules`, a hold is an Ask (today refused `gate.not_built`, G68: a hold
  fails closed), a warning or a rule not judged is a note. The content the send will show is not handed to a hook (G33):
  every rule and pattern is then not judged.
- The pure verdict (`verdict.rs`), the reader of the owner's values (`rules.rs`): see the table of old lines.
- Not declared, on purpose: the hook after the send (`egress.after_send`, Annotate). On the core as built, a hook's
  annotation and a note before the verb land in the same place (the act's measurement row), so the before hook's note
  says the same; one hook judges the content once. `egress.route` and its work: a hook may enqueue only after the verb,
  and a route to help does not deliver, so no code could reach it before G177. `egress.rows_per_question` and
  `egress.option_max_bytes`: read only by the scorer's question (G9).

## The table of old lines

| Piece (the brief, section 3) | New | Lines | Old lines it stands for |
| --- | --- | --- | --- |
| A verdict from the rules (PORT) | `src/verdict.rs` | 101 | `crates/oneiron/src/policy_model/decide.rs` 749 (the ladder and strictest-wins; the scorer's lease and backend are G9) |
| Patterns first, then the scorer (PORT) | `src/verdict.rs`, `src/rules.rs` | (above), 178 | `crates/oneiron/src/policy_model/classify.rs` 609; `crates/oneiron-policy-vocabulary/src/policy_model/pattern.rs` 298 (its checks, its roles) |
| Acting on a verdict (PORT) | `src/body.rs` | 147 | `crates/oneiron/src/policy_model/enforce.rs` 669 (deliver or nothing; the ledger, notice rows and the direct call to the trusted contact are replaced) |
| The verdict as a value (PORT) | `src/forms.rs` | 105 | `crates/oneiron/src/policy_model/verdict.rs` 400 (decision and category; confidence comes with the scorer, G9) |
| The form of the question (PORT) | not started | 0 | `crates/oneiron/src/policy_model/prompt.rs` 433 (G9; only `decision_severity` is ported, into `Action::strictness`) |
| The declaration, the hook, the route to help (REWRITE) | `src/declaration.rs`, `src/lib.rs` | 77, 110 | cases of `doors.rs` 286, `in_force.rs` 229 |
| Total | | 718 | 2,860 of the brief's rows (3,158 with `pattern.rs`) |

Every rule of the old files kept, and where: the ladder allow 0, warn 1, reword 2, route to help 3, block 4, hold 5
(`Action::strictness`); a later rule replaces only when strictly stricter, so of equals the first written stands
(property `the_strictest_stands_and_the_first_written_of_equals`); a `decide` hit is the verdict and spares the scorer,
`escalate` (the default) asks it, `log` records only; FIX 10033's kin (the old fix, `classify.rs`'s stateless owner
classification: an ordinary hold or block is never turned into an allow while the policy moves; here, as the rules
move by an added entry, property `no_entry_added_beside_the_others_loosens_the_verdict`: a decide hit spares the scorer only when it is a hold, so a
weaker hit never hides a rule that holds); FIX 8774, a set never refused for how many it carries (property
`every_entry_is_read_however_many`); the name's checks (not blank, at most 64 bytes, ASCII letters, digits, `_`, `-`,
`.`, unique) and the expression's (not blank, at most 512 bytes, compiles), now the keys `egress.name_max_bytes` and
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
`egress.name_max_bytes` and `egress.pattern_max_bytes` with today's values, as the guide's part 3 says of a bound the
old code held as a constant; this is not a fault (the lead's ruling on the second reading). Set below a standing
rule's length, every judgement is refused `egress.rule_unreadable`: it fails closed.

Lines kept on purpose, each from the second reading of the first build:
- THE ORDER OF `decide` HITS CHANGED. Old `pattern.rs` (the evaluation over the compiled rules) lets the FIRST written
  `decide` hit act: a later hit replaces it only for a stricter role, never for a stricter action. Here the strictest
  ACTION of all `decide` hits stands, and of equals the first written (`verdict.rs`, `stricter`): stricter than the old
  code, and what the brief's first PORT row asks.
- THE HOOK DOES NOT READ ITS INPUT FRAME. The hook is handed the verb's input frame (`HookPoint::args`) and reads none
  of it. G33 holds for a send whose input is an id (`mail.message.send` takes the draft's id: the text the send will
  show is not in the frame); it does not hold for a verb whose input carries the text itself. Reading the frame of
  such a verb waits for the hook's next run (the hook is not changed in this run).
- THE RULE'S UNUSED FIELDS. `Rule::rule` (the rule in words), `Rule::person` and `Rule::why` are read and checked
  (`rules.rs`) and used by nothing: the rule in words and its why go to the scorer (G9); the person a hold asks first
  is G168. They stay read, so that a value the Owner writes today is refused today when it does not read.
- THE POWER TO SEND IT ASKS. The declaration asks, in its own Grant, the powers `mail.message.send` and
  `channels.send`: the Gate runs a hook on another pack's verb only where its pack's Grant reaches that verb. A guard
  thus holds the power to send. The brief names only its nested calls. Filed for the lead under G33; the core's
  landing 22 offers `run_before(&VERB)`, the power of no verb (shared core page 13, line 2): the hook's next run takes
  it (a change of what the hook stands on, outside this run).
- `Tier` (`forms.rs`) is this pack's form of the tier of a route to help; `trusted-contact` reads it from `egress.help`
  by this form and builds no second type for it (a NAMES line for the lead).

After the merge of the core's landing 25 (with landing 22; mend run 2): a hook is handed its own pack's Settings
(shared core page 13, line 1). The pin of sentence 1's test, the note "the hook was not handed the keys of egress",
went red and is turned round: that note now stands on no row. EGRESS-CR-1 looks answered; what the hook judges with
its keys (sentences 2 to 6) is for the hook's next run, and the lines above that say the hook is handed the verb's
pack's Settings are read as of the first build. `egress.judge` handed no key of the pack is refused
`egress.rules_not_handed`, never judged as "no rule".

## What stays after an erase, and why

Nothing of this pack's holds content. A row of `egress.help` holds the judged act's id, the rule's name, the tier and
the person's id; it names the row the text came from as its source, so that row's erase takes it (proved with the body
switched off). The text a caller hands `egress.judge` is in no stored row before or after (proved by a scan of every
stored row, which sees the draft's words where they are). The owner's rules stay in his Settings and his signed acts:
they are his, not the judged content.

## What is NOT done, each with its reason

- The hook judges no rule on a send: EGRESS-CR-1 (it is not handed its own keys) and G33 (not handed the content).
- A hold through a hook: G68 (`gate.not_built`); a route to help from the hook: G177; a hold that asks a named person
  first: G168; a warning as a notice to a person: G84.
- The scorer: G9 (`checkin.decide`); the question's form waits for it (the published `TypedQuestion` carries no text).
- `egress.help` read by the Owner and the person concerned alone: G95 (`SubjectAndOwner` is refused at the install);
  built with `ReadersOfSources`.
- The receipt's end word for `egress.judge` (`Answer::ending_in`, core page 06, coming): the outcome words are already
  declared as receipt words; one line when it lands.
- Sentence 8 for an agent person: not tried.

## The names others lean on

`egress.judge` with `JudgeArgs { text, about }` and `Verdict { word, rule, deliver, matched, not_judged, help }`; the
words `egress.passed`, `.warned`, `.write_again`, `.route_to_help`, `.stopped`, `.held`, `.not_judged`, and its refusals `egress.rule_unreadable`, `.text_too_long`, `.no_such_entry`,
`.rules_not_handed`; the kind
`egress.help` (`HelpRow { act, rule, tier, person }`, `Tier { Concern, Imminent }`, key `RowKey::by_id(egress.help,
<act>)`, stored by name); the keys `egress.on`, `egress.rules`, `egress.patterns`, `egress.reach` (RISKY) and the form of
one entry (`src/rules.rs`, its header). A `voice` that calls `egress.judge` asks its power in its own Grant; the verb's
undo is one-way, so a call that is not the Owner's may be held.

## Points (`id | kind | weight | one line`)

eg-1 | CONTRACT-GAP | heavy | EGRESS-CR-1: a hook is handed the verb's pack's Settings; a guard cannot read its own rules.
eg-2 | CONTRACT-GAP | light | EGRESS-CR-2: an `Exact` selector of another pack's verb refuses a build without that pack; built by prefix.
eg-3 | SILENT | light | The tests use the mail pack's own harness by path (`tests/egress/main.rs`), not a copy: a change there reaches these tests.
eg-4 | SILENT | light | Two rules of one name at a parent and a child place meet as two entries and the set is refused (`egress.rule_unreadable`): fails closed.

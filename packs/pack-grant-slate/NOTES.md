# pack-grant-slate: notes of the first build

## The three numbers
- Lines of Rust, tests apart: 1,469 (1,334 not blank; tests 479; the crate 1,948; `tools/check_budget.py`: ok). The old code it
  stands for: 5,889 lines (14 files of the old `crates/oneiron/src/connector_key/`), of which 679 are dropped.
- `cargo check -p pack-grant-slate` after a one-line edit: 0.70 s (median of 3 on the builders' machine, shared, load near 39); the workspace check after the edit 0.62 s.
- `cargo test -p pack-grant-slate`: 22 tests (13 pure, 9 through the base host), 3.75 s (`crate_seconds.sh`, measured at 21 tests); `tools/test_change.py`:
  1 member, 22 passed, 0 failed, 0 ignored, 0.9 s run.

## The gate (the brief's section 6), sentence by sentence
| # | sentence (short) | result | test or need |
|---|---|---|---|
| 1 | a read, a send and a delete are drafted; nothing granted yet | PASSED | `a_description_with_a_read_a_send_and_a_delete_is_drafted_and_nothing_is_granted` |
| 2 | one ask, one answer, one commit of the core's rows naming the slate | NOT PASSED | G6, G172, the trial's CR-agents-at-work-3 |
| 3 | a fourth thing asks alone; a removed one drops; a narrower carries; the old hash is refused | PASSED | `a_fourth_thing_asks_alone_a_removed_one_drops_and_an_accept_of_the_old_hash_is_refused` |
| 4 | an agent's slate of one wider row; its own accept refused | PASSED | `an_agent_proposes_a_wider_row_for_itself_and_its_own_accept_is_refused` |
| 4 | a holder narrows a row with no ask | NOT PASSED | G172 (a narrowing is a mode row about one thing of one actor, or the core's narrowing of a Grant) |
| 5 | a charter compiled and staged; after the yes a change breaks the stamp | PASSED (whole charter) | `a_charter_is_compiled_and_staged_and_a_change_after_the_yes_breaks_its_stamp` |
| 5 | "for the rows that changed"; an act judged by the compiled rows | NOT PASSED | G6 (the rows become mode rows and lines only through the one yes); SLATE-CR-1 |
| 6 | the key at its default: no "never ask"; an agent cannot switch it; a private class at the public ceiling | PASSED | `with_the_key_at_its_default_no_draft_proposes_never_ask_and_an_agent_cannot_switch_it` (the agent holds `setting.set` and changes a normal key; the risky one ends `setting.risky_needs_owner`) |
| 7 | a member with no `slate.read` reads nothing | PASSED | `a_member_who_holds_no_slate_read_at_the_place_reads_no_slate` (no power at the place: `grant.missing_power`; the power at another place: nothing of this one) |
| 7 | an erase of an agent removes its charter and the answers sourced only on it | NOT PASSED | SLATE-CR-2 |
| 8 | an accepted send still meets its class's mode; with the pack off a server is still admitted; the model call on `model-routing`'s line | NOT PASSED | G6 (no mode row is written); the admission is `tool-connectors`'; no model call is built (`model-routing` has no names yet) |

The four every pack owes: installed and used with no step by hand (every test: `install`, one tick); close, reopen and
tick (`a_slate_accepted_reads_the_same_once_after_a_close_a_reopen_and_a_tick`); a second reader (sentence 7); an
erase with the body switched off (`with_the_pack_switched_off_an_erase_of_a_charter_leaves_none_of_its_words`, a
scan of every stored row for the charter's words, asserted present before).

A member's own accept is a write that asks the Owner: the test confirms that ask with the core's verb (the
set-up's `answer_the_one_open_ask`) so that the body runs and refuses `slate.own_reach`; the slate stays `drafted`.

## The old lines
| piece | mark | old file (lines) | new file (lines) |
|---|---|---|---|
| the drafter by rule | PORT | `slate_draft.rs` (669) | `src/draft.rs` (207) |
| the grammar of a charter, its two hashes | PORT | `charter.rs` (540) | `src/charter.rs` (162) |
| the delta after a drift | PORT | `slate_revision.rs` (480), `lifecycle/staged_slate.rs` (373), the widening rules of `slate.rs` | `src/delta.rs` (132) |
| refusals become a proposal to widen | PORT | `slate_scope_signal.rs` (449) | NOT STARTED (G15: the Gate's receipts are not readable by a body) |
| the declaration and the slate | REWRITE | `slate.rs` (1376), `codec/charter.rs` (138), `setting_keys.rs` (82) | `src/lib.rs`, `src/forms.rs`, `src/declaration.rs`, `src/body/mod.rs` (968) |
| the one yes | REWRITE | `lifecycle/tool_grant.rs` (797), `tool_grant/doors.rs` (95), `lifecycle/charter_ops.rs` (211) | the slate's own state and a charter's stamp in `accept` (G6 for the rest) |
| a holder's narrowing, the settings read at a call | DROP | `slate_holder.rs` (392), `slate_setting.rs` (164) | none: a narrowing is the core's |
| a standing answer of its own for "stop asking" | DROP | `tool_remember.rs` (123) | none: a mode row (G172); proposed only with `slate.offer_never_ask` on |

Rules of the old files and where they stand:
- Kept: the four modes and their order; the traits of a row (read, destroys, spends, sends outward, header, elicitation,
  personal, secret); a parameter that reaches the wire as a header is its own class; a stricter mode on at least
  `slate.rulings.min_actors` actors and more than half; "always allow" only when every trait agrees and the key is on
  (the weakest trait named); the elicitation row by rule only; the newest accepted slate of each actor counts once per
  trait and mode; the charter grammar's six forms with the old refusal texts, the fail-closed compile with the line
  number, CRLF read as LF, rows sorted and without repeats, `*` refused as a cap's channel, a number from 1; the
  widening rules (a wider class, a new header, a new effect, a looser mode, a new power; a row at "never allow" asks
  nothing); FIX 988 and FIX 9304 (the accept names both hashes); FIX 11677 (the accepted slate stands while a wider
  one waits); FIX 8753 (the stamp binds both hashes); FIX 8681 and FIX 6041 (a revision that reaches no further stands
  under the yes already given: `a_drift_that_reaches_no_further_stands_under_the_yes_already_given`); a tool server
  with no tool is refused (the old `validate`).
- FIX 8684 (the count of tools refuses nothing) against the five rules' "bound what you take in": the ceiling is
  4,096 things, far above any server seen; a line for the lead. FIX 8689 (a tool's price) is not carried: a price and
  its reservation are Line's (G152) and `tool-connectors`'.
- Changed, by choice: a changed SHAPE of a thing (the caller's hash of its text, schema and destination) is a widening
  where the old code carried an input schema that provably narrowed (`schema_narrows`): it asks more, never less. A
  change of data class is a widening when the new class is later in the order public, personal, secret, header (the
  old code carried by a table of pairs). A cap's channel is trimmed and lowercased (the old `normalize_connector_key`
  was not read in full: a second reader should compare).
- Gone, by the brief: the currency table (Line converts; the unit is kept as written, 1 to 16 letters or digits), the
  hashes' own domain tags (the core's fingerprint), the capability form `never key ...` and the scoped-channel second
  entry (a mode row, G172), the model rungs of the drafter (below).

## Choices
- `// NAMES[model-routing]`: the drafter asks no model in this build; the rule always answers. When `model-routing`
  publishes its names, the model is asked only for a row the rule cannot say, one typed choice a row, and a model that
  abstains, fails or answers outside the options leaves the rule's row.
- No receipt word is declared (SLATE-CR-3): a body's answer cannot end its receipt in one, and a word no code ends
  in would be an untrue declaration.
- `slate.ruling` is not declared: no code would write it; the earlier answers are counted from the accepted slates at
  each draft (the brief's section 9 doubts the kind too).
- The undos: `slate.draft` and `slate.diff` are undone by `slate.discard`; `slate.edit`, `slate.discard`,
  `slate.charter.compile` and `slate.accept` name none (`Unstated`): the brief's "discard undoes an edit" and "draft
  undoes a discard" would be untrue.
- A slate's id is a fingerprint of the act that drafted it: a repeat of the act meets the same row.
- `// CHOICE[slate-3]`: a tool server gets no Grant; its `powers` are empty.

## What stays after an erase
- `slate.slate` rows: erased with nothing (the brief: the record of what was agreed). They hold the names of things,
  the rule's reasons, powers' names and hashes: no word a person wrote, unless an actor's description puts one in a
  thing's name (the brief's own doubt; a second reader should rule).
- The charter's text and its compiled rows go with the charter (proved by the scan). An agent's erase does not reach
  them yet (SLATE-CR-2).
- The Gate's kept answers of writes hold ids, hashes, counts and states only.

## Not done
- Sentence 2 and 8 (G6, G172, CR-agents-at-work-3): the core's writes of the one yes.
- The proposal to widen from repeated refusals (G15).
- A cap of spend in force (G152): a `cap spend` row is compiled and shown, not in force.
- The model call of the drafter (`model-routing` names).
- Per-row stamps of a charter ("the rows that changed"): the stamp binds the whole charter.
- The receipt words of the brief (`drafted`, `edited`, `accepted`, `carried`, `asked_again`, `dropped`,
  `broken_by_drift`, `compiled`): SLATE-CR-3, a body's answer carries no receipt word.

## Names other packs lean on
`slate.draft` and `slate.diff` with the resolved description (`forms.rs`: `Description`, `Thing`, `DataClass`,
`ActorKind`), their answers `SlateAnswer` and `DiffAnswer`, the states `Drafted`, `Accepted`, `Discarded`, and the
refusal words in `src/lib.rs` (`slate.hash_differs` and the others). No port, no heard kind. The full list is in the
job's `NAMES.md` at the builders' lead.

# pack-grant-slate: notes after the mend run (the second reading of the first build)

## The three numbers
- Lines of Rust, tests apart: 1,596 (the first build: 1,478); tests 645 (479). The old code it stands for: 5,889 lines
  (14 files of the old `crates/oneiron/src/connector_key/`), of which 679 are dropped.
- `cargo check -p pack-grant-slate` after a one-line edit: 0.54 s; the workspace check after that edit 1.13 s
  (`tools/crate_seconds.sh`, on the builders' machine, shared).
- `cargo test -p pack-grant-slate`: 2.78 s (the same tool).
- 27 tests: 14 pure, 13 through the base host; 26 pass and 1 is red on the core as merged (SLATE-CR-7, below).

## The gate (the brief's section 6), sentence by sentence
| # | sentence (short) | result | test or need |
|---|---|---|---|
| 1 | a read, a send and a delete are drafted; nothing granted yet | PASSED | `a_description_with_a_read_a_send_and_a_delete_is_drafted_and_nothing_is_granted` |
| 2 | one ask, one answer, one commit of the core's rows naming the slate | NOT PASSED | G6, G172, the trial's CR-agents-at-work-3 |
| 3 | a fourth thing asks alone; a removed one drops; a narrower carries; the old hash is refused | PASSED | `a_fourth_thing_asks_alone_a_removed_one_drops_and_an_accept_of_the_old_hash_is_refused` (the compare of the hashes); `a_newer_draft_or_diff_makes_the_older_draft_of_that_actor_unacceptable` (a drift while a draft waits: FIX 988, FIX 9304) |
| 4 | an agent's slate of one wider row; its own accept refused | PASSED for the actor the slate bounds | `an_agent_proposes_a_wider_row_for_itself_and_its_own_accept_is_refused`. The "agent" of that test is a person let in: the core has no holder of kind agent. |
| 4 | the agent or pack that PROPOSED a slate under another actor's id does not accept it | PASSED for a pack, a machine and an agent acting for a person (`neither_the_actor_a_slate_bounds_nor_the_agent_or_pack_that_proposed_it_accepts_it`, the rule alone; no door of the set-up calls as one); NOT PASSED for an agent let in as a person that drafts in its own name | SLATE-CR-4 |
| 4 | a holder narrows a row with no ask | NOT PASSED | G172 |
| 5 | a charter compiled and staged; the yes stamps it; a change of its document by another hand breaks the stamp | PASSED | `a_charter_is_staged_the_yes_stamps_it_and_a_change_of_its_document_by_another_hand_breaks_the_stamp` (the other hand is the core's `memory.edit_document`, called by the Owner; the stamp is read against the document as it reads now) |
| 5 | the yes stamps only the charter he reviewed | PASSED | `a_charter_changed_between_the_review_and_the_yes_is_not_stamped` (the old `lifecycle/charter_ops.rs`, FIX 8682: other hashes, another agent's slate, a text changed since the review) |
| 5 | a new compile waits beside the rows in force and changes none | NOT PASSED on the core as merged | SLATE-CR-7: `a_new_compile_waits_beside_the_stamped_rows_and_changes_none_in_force` is RED (the Gate refuses a body's second put of an entity with no source). The same flow passed before the merge that brought that check. The test stays, unignored, and passes when the core takes the second put. |
| 5 | "for the rows that changed"; an act judged by the compiled rows | NOT PASSED | G6 (the rows become mode rows and lines only through the one yes) |
| 6 | the key at its default: no "never ask"; an agent cannot switch it; a private class at the public ceiling | PASSED | `with_the_key_at_its_default_no_draft_proposes_never_ask_and_an_agent_cannot_switch_it` (the agent's change of a normal key is held for an ask; the risky one ends `setting.risky_needs_owner`) |
| 7 | a member with no `slate.read` reads nothing | PASSED | `a_member_who_holds_no_slate_read_at_the_place_reads_no_slate` |
| 7 | an erase of an agent removes its charter and the answers sourced only on it | NOT PASSED | SLATE-CR-2 (not built through an entry that hears the agent's kind: that entry runs on the home machine only and a body's delete does not travel) |
| 8 | an accepted send still meets its class's mode; with the pack off a server is still admitted; the model call on `model-routing`'s line | NOT PASSED | G6 (no mode row is written); the admission is `tool-connectors`'; no model call is built |

The four every pack owes: installed and used with no step by hand (every test: `install`, one tick); close, reopen and
tick (`a_slate_accepted_reads_the_same_once_after_a_close_a_reopen_and_a_tick`); a second reader (sentence 7); an
erase with the body switched off, twice: `with_the_pack_switched_off_an_erase_of_a_slate_leaves_no_word_and_no_row_of_it`
and `with_the_pack_switched_off_an_erase_of_a_charter_leaves_none_of_its_words` (a block in force and a staged
proposal), each a scan of every stored row, the words asserted present before.

Also: `a_drift_that_reaches_no_further_stands_under_the_yes_already_given` (FIX 8681, FIX 6041; and the base of a
diff: a diff from a superseded slate is refused `slate.not_newest`, an actor with no accepted slate `slate.not_accepted`).

## What the mend run changed, and why
- THE YES AND THE CHARTER. `slate.accept` carries `charter: Option<CharterYes>` (the charter's id and both hashes he
  reviewed). The staged block is stamped only when it is the slate's own agent's, both hashes are the staged ones
  and the document still reads the text those rows were compiled from; `None` stamps nothing. The stamp is read
  against the document as it reads now (`charter::in_force`, called by the read's door): while a proposal waits the
  document reads the proposal and the block in force stands by its rows; any other text breaks the stamp. A compile writes `<charter>/staged` and never `<charter>/rows`: a proposal changes no
  enforcement. One charter for each (agent, place): the entity's origin is a fingerprint of the two, and both
  blocks are read with one `get` under the entity's id.
- THE BASE OF A DIFF is the actor's newest accepted slate inside the call's place (by the moment of the write that
  accepted it; two accepted in the same millisecond: the higher id), found by the body.
- ONE STAGED SLATE for an actor: a draft or a diff discards the actor's other drafted slates in its batch.
- WHO DRAFTED is stored (`drafted_by`, the proved caller) with `proposed`: a pack, a machine or an agent acting for a
  person (`for_whom` is not the actor). Such a proposer and the actor the slate bounds do not accept it.
- AN ERASE LEAVES NOTHING OF A SLATE. Its words (the description with the names of things and powers, the rows as
  drafted with their reasons, the subjects that dropped) are the text of a record of Memory's (`slate.description`);
  the row of `slate.slate` holds ids, hashes, modes and states, is keyed `<record id>/slate` and is named in the
  record kind's `erased_with`. The slate's id is the record's id. An edit changes modes in the row only (a record's
  content is not replaced). The record's text is the encoded form of the words, one character for each byte (a
  record's text is a string): a name in ASCII reads in it as it is, which is what the scan of the test looks for.
- The undos: every write is `Unstated` now. A draft and a diff discard the actor's earlier draft, which a discard of
  the new slate does not bring back, and a diff that reaches no further writes an accepted slate.
- `RulingSeen` has one count (`actors`); the delta and the count of earlier answers build one map of names for each
  description; the test alias module is gone; the two loose assertions name the outcome they expect.

## The old lines
| piece | mark | old file (lines) | new file (lines) |
|---|---|---|---|
| the drafter by rule | PORT | `slate_draft.rs` (669) | `src/draft.rs` (208) |
| the grammar of a charter, its two hashes | PORT | `charter.rs` (540) | `src/charter.rs` (162) |
| the delta after a drift | PORT | `slate_revision.rs` (480), `lifecycle/staged_slate.rs` (373), the widening rules of `slate.rs` | `src/delta.rs` (134), the base and the one staged slate in `src/body/mod.rs` |
| refusals become a proposal to widen | PORT | `slate_scope_signal.rs` (449) | NOT STARTED (G15: the Gate's receipts are not readable by a body) |
| the declaration and the slate | REWRITE | `slate.rs` (1376), `codec/charter.rs` (138), `setting_keys.rs` (82) | `src/lib.rs`, `src/forms.rs`, `src/declaration.rs`, `src/body/mod.rs` (1,092) |
| the one yes | REWRITE | `lifecycle/tool_grant.rs` (797), `tool_grant/doors.rs` (95), `lifecycle/charter_ops.rs` (211) | the slate's own state and a charter's stamp in `accept` (G6 for the rest) |
| a holder's narrowing, the settings read at a call | DROP | `slate_holder.rs` (392), `slate_setting.rs` (164) | none: a narrowing is the core's |
| a standing answer of its own for "stop asking" | DROP | `tool_remember.rs` (123) | none: a mode row (G172); proposed only with `slate.offer_never_ask` on |

Rules of the old files and where they stand:
- Kept: the four modes and their order; the traits of a row; a parameter that reaches the wire as a header is its own
  class; a stricter mode on at least `slate.rulings.min_actors` actors and more than half; "always allow" only when
  every trait agrees and the key is on; the elicitation row by rule only; the newest accepted slate of each actor
  counts once per trait and mode; the charter grammar's six forms with the old refusal texts, the fail-closed compile
  with the line number, CRLF read as LF, rows sorted and without repeats, `*` refused as a cap's channel, a number
  from 1; the widening rules; FIX 988 and FIX 9304 (the accept names both hashes; one staged slate); FIX 11677 (the
  accepted slate stands while a wider one waits, and it is the base); FIX 8682 (the yes presents again both hashes of
  the charter he reviewed); FIX 8753 (one stamp binds both hashes of the whole charter); FIX 8681 and FIX 6041; a
  tool server with no tool is refused.
- FIX 8684 (the count of tools refuses nothing) against the five rules' "bound what you take in": the ceiling is
  4,096 things; a line for the lead. FIX 8689 (a tool's price) is not carried: Line's (G152) and `tool-connectors`'.
- Changed, by choice: a changed SHAPE of a thing is a widening where the old code carried an input schema that
  provably narrowed: it asks more, never less. A change of data class is a widening when the new class is later in
  the order public, personal, secret, header. A cap's channel is trimmed and lowercased.
- Gone, by the brief: the currency table, the hashes' own domain tags, the capability form `never key ...`, the model
  rungs of the drafter.

## Choices
- `// NAMES[model-routing]`: the drafter asks no model in this build; the rule always answers.
- No receipt word is declared (SLATE-CR-3). `slate.ruling` is not declared: no code would write it.
- The charter's document holds the newest text compiled: the text is kept once, in the document. While a proposal
  waits, the text of the block in force is not readable (its hash and its rows are); an act is judged by the rows.
- `slate.read` finds a charter by the id `slate.charter.compile` answered, not by its agent (SLATE-CR-6).
- `// CHOICE[slate-3]`: a tool server gets no Grant; its `powers` are empty.

## What stays after an erase
- Of a slate: nothing. The erase of its record (`memory.erase` with the record's key) takes the words, the row of
  `slate.slate`, the lineage and the archive mark, with this pack switched off (proved by the scan). Each slate is
  erased by its own record: a revision is a slate of its own with its own words.
- Of a charter: nothing. Its text, the block in force and a staged proposal go with the entity (proved by the scan).
  An agent's erase does not reach its charter yet (SLATE-CR-2).
- The Gate's kept answers of writes hold ids, hashes, counts and states only.

## Not done
- Sentence 2 and 8 (G6, G172, CR-agents-at-work-3): the core's writes of the one yes.
- Sentence 5's "a new compile waits beside the rows in force" has no passing test on the core as merged (SLATE-CR-7),
  and its "rows that changed" waits for G6.
- The agent named in a compile is not checked against the act's view (SLATE-CR-5).
- The proposal to widen from repeated refusals (G15). A cap of spend in force (G152).
- The model call of the drafter (`model-routing`'s names are published; not wired).
- The receipt words of the brief (SLATE-CR-3).

## Names other packs lean on
`slate.draft` and `slate.diff` with the resolved description (`forms.rs`: `Description`, `Thing`, `DataClass`,
`ActorKind`), `slate.accept` with `AcceptArgs` and `CharterYes`, the answers `SlateAnswer` and `DiffAnswer`, the
states `Drafted`, `Accepted`, `Discarded`, and the refusal words in `src/lib.rs`. No port, no heard kind. The full
list is in the job's `NAMES.md` at the builders' lead.

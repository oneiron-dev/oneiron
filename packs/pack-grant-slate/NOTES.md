# pack-grant-slate: notes after the fourth mend run (goes_with: an agent's erase takes its charter and slate)

## The three numbers
- Lines of Rust, tests apart: 1,961 (the third mend run: 1,942; the second: 1,852; the first: 1,596; the first
  build: 1,478); tests 1,079 (1,016; 860; 645; 479). The old code it stands for: 5,889 lines (14 files of the old
  `crates/oneiron/src/connector_key/`), of which 679 are dropped.
- `cargo check -p pack-grant-slate` after a one-line edit: 0.30 s; the workspace check after that edit 0.39 s
  (`tools/crate_seconds.sh`, on the builders' machine, shared).
- `cargo test -p pack-grant-slate`: 4.81 s by the same tool (the gate's binary ran 0.4 s).
- 45 tests: 19 pure, 26 through the base host; all pass.

## The gate (the brief's section 6), sentence by sentence
| # | sentence (short) | result | test or need |
|---|---|---|---|
| 1 | a read, a send and a delete are drafted; nothing granted yet | PASSED | `a_description_with_a_read_a_send_and_a_delete_is_drafted_and_nothing_is_granted` |
| 2 | one ask, one answer, one commit of the core's rows naming the slate | NOT PASSED | G6, G172, the trial's CR-agents-at-work-3 |
| 3 | a fourth thing asks alone; a removed one drops; a narrower carries; the old hash is refused | PASSED | `a_fourth_thing_asks_alone_a_removed_one_drops_and_an_accept_of_the_old_hash_is_refused`; `a_newer_draft_or_diff_makes_the_older_draft_of_that_actor_unacceptable` (a drift while a draft waits: FIX 988, FIX 9304) |
| 4 | an agent's slate of one wider row; its own accept refused | PART | PASSED for the actor the slate bounds: `an_agent_proposes_a_wider_row_for_itself_and_its_own_accept_is_refused` (the "agent" is a person let in: the core has no holder of kind agent). The proposer under another actor's id: the rule alone (`neither_the_actor_a_slate_bounds_nor_the_agent_or_pack_that_proposed_it_accepts_it`); no door of the set-up calls as a pack, a machine or for another person. Missing: an agent let in as a person that drafts in its own name (SLATE-CR-4); a holder narrows a row with no ask (G172) |
| 5 | a charter compiled and staged; the yes stamps it; a change of the text breaks the stamp; an act judged by the rows | PART | PASSED: staged, stamped, broken by another hand (`a_charter_is_staged_the_yes_stamps_it_and_a_change_of_its_document_by_another_hand_breaks_the_stamp`); the yes stamps only the proposal he reviewed (`a_charter_changed_between_the_review_and_the_yes_is_not_stamped`); a proposal waits beside the rows in force (`a_new_compile_waits_beside_the_stamped_rows_and_changes_none_in_force`); a broken stamp stays broken under a new compile until a yes, and the charter's yes leaves the slate in force as it stands (`a_broken_stamp_is_not_in_force_under_a_new_compile_until_a_yes_which_leaves_the_slate_in_force_as_it_stands`); a decline (`the_owner_declines_a_staged_charter_and_the_rows_in_force_stand`). Missing: "for the rows that changed" and an act judged by the compiled rows (G6: the rows become mode rows and lines only through the one yes); the agent named in a compile is any id (SLATE-CR-5) |
| 6 | the key switched off: no "never ask" (by default a draft may offer it, and only the Owner's yes gives it); an agent cannot switch it; a private class at the public ceiling | PASSED | `with_the_key_at_its_default_no_draft_proposes_never_ask_and_an_agent_cannot_switch_it` |
| 7 | a member with no `slate.read` reads no slate, charter or earlier answer; an agent's erase removes its charter, and an earlier answer whose only source is gone goes with it | PART | PASSED at the pack's door: `a_member_who_holds_no_slate_read_at_the_place_reads_no_slate`. PASSED, the erase (SLATE-CR-2, built by the core: `goes_with`): `with_the_pack_switched_off_an_erase_of_an_agent_takes_its_charter_and_its_slate_and_a_tool_servers_slate_stands`: with the body switched off the Owner's erase of an agent of the vault takes its charter (the entity with its document, the stamped block, the staged block) and its accepted slate (the record of its words and the slate's row, the only source the Owner's earlier answers about it are counted from at each draft); a tool server's slate stands; a scan of every stored row, the words asserted first in `slate.charter_rows`, `slate.description` and `memory.document`. At Memory's own door (`a_holder_of_memorys_read_with_no_slate_read_reads_none_of_the_owners_earlier_answers`): a holder of `memory.read` at the place reads none of the Owner's earlier answers and no row of the slate table (the modes), but he DOES read the record of a description (what the actor said of itself) and, by the same door, a charter's stamped text. Missing: that (SLATE-CR-8: both higher bands were tried in the third mend run, the record and the charter stamped `SENSITIVE` and then `RESTRICTED`, and the same holder of `memory.read` read the same three records at each: a band does not keep him out, the need stands) |
| 8 | an accepted send still meets its class's mode; with the pack off a server is still admitted; the model call on `model-routing`'s line | NOT PASSED | G6 (no mode row is written); the admission is `tool-connectors`'; no model call is built |

The four every pack owes: installed and used with no step by hand (every test: `install`, one tick); close, reopen and
tick (`a_slate_accepted_reads_the_same_once_after_a_close_a_reopen_and_a_tick`); a second reader (sentence 7); an
erase with the body switched off, twice: `with_the_pack_switched_off_an_erase_of_a_slate_leaves_no_word_and_no_row_of_it`
(an accepted slate, a drafted revision and a discarded, archived draft) and
`with_the_pack_switched_off_an_erase_of_a_charter_leaves_none_of_its_words` (a block in force and a staged proposal
with its text), each a scan of every stored row, the words asserted present before; and the agent's erase of
sentence 7.

The fourth mend run's two through the host, each red on the code before its mend:
`with_the_pack_switched_off_an_erase_of_an_agent_takes_its_charter_and_its_slate_and_a_tool_servers_slate_stands`
(on the code before: four rows kept the agent's words: the document, the record, both blocks) and
`an_agents_own_charter_is_stamped_by_the_owners_yes_under_the_label_of_the_writer_who_stamps` (on the code before:
the Owner's yes on a charter an agent drafted was refused, `memory.source_not_the_writers`: the body labelled the
text `Generated` under a human writer, which Memory refuses).

Also: `a_drift_that_reaches_no_further_stands_under_the_yes_already_given` (FIX 8681, FIX 6041; the base of a diff),
`a_member_drafts_while_the_owners_draft_waits_and_the_owners_yes_still_passes`,
`a_draft_and_a_yes_at_another_place_leave_this_places_draft_of_the_actor_staged`,
`each_done_write_ends_its_receipt_in_the_word_of_what_it_did`.

The third mend run's five through the host (each red on the body before its mend) and one pure
(`words_read_whole_only_when_both_hashes_worked_out_again_are_the_rows`: the check of the two hashes alone):
`a_record_redacted_by_another_hand_under_the_yes_reads_as_a_broken_slate_that_gives_nothing`,
`a_member_archives_the_record_of_a_slate_in_force_and_the_slate_still_reads_by_its_row`,
`a_member_archives_a_stamped_charters_entity_and_its_rows_stay_in_force`,
`a_diff_whose_kind_differs_from_its_bases_is_asked_again`,
`the_decline_and_the_compile_declare_that_they_lose_a_proposals_text_for_good`.

## How it stands after the three mend runs
- A SLATE IS OF (ACTOR, PLACE). Every verb reads and writes inside the call's place. "One staged slate", "the slate
  in force" and "the newest accepted" are said of one actor at one place: a draft or a yes at another place touches
  nothing here (the test at two places, side by side). A call at an OUTER place reaches the slates of the places
  inside it (its draft discards the same drafter's drafts there, its yes the actor's other drafts there); a call at
  an INNER place reaches none of the outer one, so a draft inside leaves the outer draft acceptable. The inner and
  outer case has no test.
- THE CHARTER. One charter for each (agent, place): an Entity whose origin is a fingerprint of the two. ITS DOCUMENT
  IS THE TEXT LAST STAMPED and changes only at a yes. `slate.charter.compile` writes the proposal, its text and its
  compiled rows, into the block `<charter>/staged` (a row keyed under the entity's stored id, of a kind the entity's
  `erased_with` names) and never the document; a new compile replaces the proposal that waits. The yes
  (`slate.accept` with `CharterYes`: the charter's id and both hashes he reviewed) is refused unless the hashes are
  those of the staged text and rows worked out at the yes; it then writes that text as the document, whole, and
  moves the block to `<charter>/rows`. The block in force is in force only while its stamped hash is the hash of the
  document as it reads now (`charter::in_force` at every read): another hand's edit breaks the stamp, no compile
  mends it, the next yes does. `slate.read` gives the block in force, the staged block and the staged text.
- THE CHARTER'S YES IS A DOOR OF ITS OWN (the old `lifecycle/charter_ops.rs`): named on a drafted slate of the agent
  it accepts that slate and stamps; named on the agent's slate IN FORCE it stamps and leaves that slate as it
  stands. `slate.discard` with a charter's id declines the proposal (the old `discard_connector_charter`).
- THE BASE OF A DIFF is the actor's newest accepted slate at the place, found by the body: among his accepted slates
  one that another accepted slate revises is superseded whatever the stamps say; of the rest the latest write (then
  the higher id).
- ONE STAGED SLATE FOR EACH DRAFTER. A draft or a diff discards the same drafter's earlier drafted slates of that
  actor; another drafter's slate stands (a member's draft takes nothing from the Owner's review). The accept of one
  slate discards the actor's other drafted slates. A discarded slate's record is archived: `slate.read` gives it no
  more, a yes on it is refused `slate.not_drafted`, and an erase of its record still takes everything.
- WHO DRAFTED is stored (`drafted_by`, the proved caller) with `proposed`: a pack, a machine or an agent acting for a
  person. Such a proposer and the actor the slate bounds do not accept it; the Owner who drafts may say yes (the
  lead's ruling). A charter's text is written as stated by a person only when a person compiled it for themself.
- THE WORDS OF A SLATE are the text of a record of Memory's (`slate.description`), written as PLAIN LINES
  (`src/record.rs`: one thing a line, fields parted by tabs, a tab or a line end inside a name written with a
  backslash): the actor's id, its kind, its powers, its things, the rows (subject, class shown, ask, reason) and
  what dropped. Memory's readers at the place read that record, so it holds NO MODE (the modes are in the row of
  `slate.slate`, which Memory's door does not give) and NO LINE THAT RESTATES THE OWNER'S EARLIER ANSWERS: a row
  his answers shaped stores the fixed reason `draft::BY_EARLIER_ANSWERS`, and `slate.read` works the line out at
  each read ("you chose always ask for ... on 2 of 2 actors"), from the answers as they stand then.
- WHAT ARRIVES IS DATA, NOT PROOF. The words are Memory's record, and Memory's own verbs reach it under the yes
  (`memory.redact` puts another text in place; `memory.archive`, which a member holds, takes it out of the view). So
  at EVERY read of a slate's words (accept, edit, diff, read, the earlier answers) the body works both hashes out
  again from the record as it reads now, the rows' hash with the modes of the row, and compares them with the row's:
  - words that differ: the slate is BROKEN. `slate.read` shows it by its row with `words: Broken` and no row, power
    or dropped thing; an accept, an edit and a diff from it are refused `slate.hash_differs`; its answers are not
    counted. It is still the actor's newest slate by its row, so no older slate comes back in force: the way on is
    a new `slate.draft`.
  - a record that is not at hand: THE ROW IS THE SLATE. `slate.read` shows it by its row (ids, hashes, state) with
    `words: NotAtHand`; a slate in force stays in force and is still the base a diff must name; an accept, an edit
    and a diff from it are refused `slate.words_not_at_hand` (nobody says yes to words he cannot read); a charter's
    yes may still name it as the agent's slate in force. Its answers are not counted while its words are away: the
    traits they are counted by are in the words. A slate this pack discarded (its record archived by the discard)
    is read no more, as before.
  - `dropped` (the things gone since the slate it revises) is under neither hash: a redaction can change that list
    alone and the slate still reads. It names things that are NOT bounded; no row, mode or power rides on it.
- A CHARTER WHOSE ENTITY IS ARCHIVED is still read by its blocks; the stamped block stays in force (the rows bound an
  agent, and a member's archive must not lift them) and `CharterSeen.document` says `NotAtHand`. A document that
  reads as another text than the stamped one still takes the block out of force (FIX 8753). The lead may rule the
  other way (out of force while the document is away): one line in `charter_seen`.
- A DIFF WHOSE KIND DIFFERS from its base's is asked again, never written accepted.
- A MEMBER'S DIFF THAT REACHES NO FURTHER replaces the slate in force with no ask (`drafted_by` the member, rows
  dropped). It only narrows, and a dropped thing is asked again when it returns; in the real flow the caller is the
  pack that refreshes a description. Written down, not changed.
- The undos: `slate.draft`, `slate.edit`, `slate.accept` and `slate.diff` are `Unstated`. `slate.discard` (class
  `checkin.class.delete_items`) and `slate.charter.compile` say what they are: ONE-WAY, with the loss "data with no
  copy". A decline deletes the only copy of a proposal's text, and a compile deletes the text of the proposal that
  waited; no verb gives either back (the caller compiles the text again if he still has it). A discard of a drafted
  slate deletes nothing (its record is archived), but the verb is one and declares its worst.
  The brief's table gives both verbs "losses: none" and its sentence 8 begins "the pack reaches none by its own
  hand": the declared loss of a proposal's text is the one loss the pack does reach, named by the lead's order of the
  third mend run. A proposal is not in force, so no bound is lost with it.

## What a reader of Memory sees today (sentence 7, need SLATE-CR-8)
A holder of `memory.read` at the place, with no `slate.read`, reads through Memory's own verbs (asserted with
`memory.read_by_kind`):
- THE RECORD OF EACH SLATE THAT STANDS (drafted or accepted; the record of a discarded slate is archived and is not
  given). Its lines, and nothing else: `actor` with the actor's id; `kind` (tool server, foreign agent, pack, own
  agent); `elicitation` when the actor may ask in the middle of a call; one `power` line for each power it asks; one
  `thing` line for each thing: its name, its class of data, its marks (read only, destroys, spends, sends outward,
  admitted by hand), the hash of its shape, the names of its header parameters; one `row` line for each row: its
  subject, the class shown, `new`, `asked again` or `carried` (against this actor's own accepted slate), the shape
  admitted by hand, and the reason; one `dropped` line for each thing gone.
- THE REASON of a row is one of the rule's fixed lines. Two of them say something of the Owner's side: a rule's row
  names the mode the rule proposed (the value of `slate.default_mode`, as in "ask when unsure: a scoped read"), and
  a row his earlier answers shaped reads "your earlier answers for things like this": THAT they shaped it, never
  which mode he chose nor on how many actors.
- A CHARTER'S ENTITY: its label ("charter") and its document, the text last stamped (the same band and the same
  door as the record; this one is not asserted by a test of its own).
He does NOT see: any mode of any row, drafted or edited (the row of `slate.slate`; Memory's `read_by_place` gives him
no row of that table: asserted); the line that restates the Owner's earlier answers; the states and hashes; a
proposal that waits for a charter, text or rows (the table `slate.charter_rows`, a plain table like the slate's;
not asserted for that table by itself).

## The old lines
| piece | mark | old file (lines) | new file (lines) |
|---|---|---|---|
| the drafter by rule | PORT | `slate_draft.rs` (669) | `src/draft.rs` (222) |
| the grammar of a charter, its two hashes | PORT | `charter.rs` (540) | `src/charter.rs` (162) |
| the delta after a drift | PORT | `slate_revision.rs` (480), `lifecycle/staged_slate.rs` (373), the widening rules of `slate.rs` | `src/delta.rs` (134), the base and the one staged slate in `src/body/mod.rs` |
| refusals become a proposal to widen | PORT | `slate_scope_signal.rs` (449) | NOT STARTED (G15: the Gate's receipts are not readable by a body) |
| the declaration and the slate | REWRITE | `slate.rs` (1376), `codec/charter.rs` (138), `setting_keys.rs` (82) | `src/lib.rs`, `src/forms.rs`, `src/declaration.rs`, `src/body/mod.rs`, `src/record.rs` (1,313) |
| the one yes | REWRITE | `lifecycle/tool_grant.rs` (797), `tool_grant/doors.rs` (95), `lifecycle/charter_ops.rs` (211) | the slate's own state in `accept`; a charter's yes on a drafted slate or on the slate in force (`stamp`); the decline of a proposal in `discard` (G6 for the rest) |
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
- The receipt words (`src/lib.rs`, `receipts`): `slate.drafted`, `slate.edited`, `slate.accepted`, `slate.compiled`, and for a
  diff `slate.asked_again` (its slate waits for a yes), `slate.dropped` (nothing asked, a thing gone) or
  `slate.carried`. The brief's `broken_by_drift` is not declared: no act ends in it (a read finds a broken stamp);
  a discard ends in no word (the brief names none). `slate.ruling` is not declared: no code would write it.
- `slate.discard` takes one id: a slate's, or a charter's (then the proposal is declined). The two ids are
  fingerprints of different things and do not meet; the input form did not change.
- Each compile puts the charter's entity again, unchanged, to learn its id (SLATE-CR-6).
- `slate.read` finds a charter by the id `slate.charter.compile` answered, not by its agent (SLATE-CR-6).
- `// CHOICE[slate-3]`: a tool server gets no Grant; its `powers` are empty.

## What stays after an erase
- Of a slate: nothing. The erase of its record (`memory.erase` with the record's key) takes the words, the row of
  `slate.slate`, the lineage and the archive mark, with this pack switched off (proved by the scan, also for a
  discarded slate whose record is archived). Each slate is erased by its own record.
- Of a charter: nothing. Its stamped text, the block in force and a staged proposal with its text go with the entity
  (proved by the scan); its kind names the lineage and the archive mark too.
- Of an agent or a person of the vault (SLATE-CR-2, built): a charter names its agent's row (`people.person`) as its
  source, and so does the record of a slate whose actor is a person of the vault; both kinds declare
  `goes_with(people.person)`. The erase of that person takes the charter (entity, document, both blocks, by the
  charter's `erased_with`) and the slate (record, row), with the body switched off. The source is named only when the
  act's view gives a row of `people.person` at the actor's id. A TOOL SERVER (and a pack, a foreign agent) is no
  person: no source is named, its slate goes with nothing and is erased by its own record, as before (the test keeps
  a tool server's slate standing). Today Memory's erase already takes a row whose only source is erased; the
  declaration is what makes it the kind's own rule.
- The Gate's kept answers of writes hold ids, hashes, counts and states only.

## Not done, said plainly
- Sentences 2 and 8 (G6, G172, CR-agents-at-work-3): the core's writes of the one yes.
- Sentence 7 at Memory's own door: a holder of Memory's read at the place reads a description's record and a
  charter's stamped text (SLATE-CR-8; `SENSITIVE` and `RESTRICTED` tried, he reads the same). The Owner's earlier answers and the modes are
  kept out of both.
- The row of a slate is keyed `<record id>/slate`, not under its actor: a row that goes with its record's erase must
  be keyed under that record's stored id (the guide, part 3), so a read of one actor's slates still scans the slate
  table of the place. Discarded slates no longer cost a read of their words (archived). Asked a third time and NOT
  DONE again, for the same reason and one more: every verb but `SlatesOf` names a slate by its id alone, so a key
  under the actor turns each get into a scan unless the input forms carry the actor too. What would do it: an
  erase that takes a table row which NAMES the record as its source (then the key is free), or the forms changed.
- The writer of a charter is the Gate's proved writer (`MemoryCalls::writer`; an agent where a stand-in gives none,
  never `Human`), and the text's source is that writer's label: the Owner's yes writes `UserStated` (he states the
  text he reviewed by its hashes), an agent's write `Generated`. Proved for an agent of the vault
  (`an_agents_own_charter_is_stamped_by_the_owners_yes_under_the_label_of_the_writer_who_stamps`). `proposed` and a
  call as a pack, a machine or for another person still have no test through the host.
- The agent named in a compile is not checked against the act's view (SLATE-CR-5).
- A plain delete of the staged block (at a yes, at a decline) comes back from a second machine at the next exchange
  (the core's known limit on deletes); the yes then finds a proposal he already answered waiting again.
- The proposal to widen from repeated refusals (G15). A cap of spend in force (G152).
- The model call of the drafter (`model-routing`'s names are published; not wired).

## Names other packs lean on
`slate.draft` and `slate.diff` with the resolved description (`forms.rs`: `Description`, `Thing`, `DataClass`,
`ActorKind`), `slate.accept` with `AcceptArgs` and `CharterYes`, `slate.discard` with `SlateRef`, the answers
`SlateAnswer` and `DiffAnswer`, `SlateSeen` (with `words`), `CharterSeen` (with `staged_text` and `document`),
`WordsState` (`Read`, `NotAtHand`, `Broken`), the word `slate.words_not_at_hand`, the states `Drafted`, `Accepted`, `Discarded`,
and the refusal words in `src/lib.rs`. No port, no heard kind. The full list is in the job's `NAMES.md` at the
builders' lead.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A charter is stamped in force only with the exact text and rows hashes the owner reviewed at the yes. Guard: `tests/gate/main.rs::sentences::a_charter_changed_between_the_review_and_the_yes_is_not_stamped`. Break: in `src/body/mod.rs`, `stamp`, `if !charter::in_force(Some((yes.text_hash, yes.rows_hash)), &text, &staged.block.rows) {` becomes `if !charter::in_force(Some((yes.text_hash, yes.rows_hash)), &text, &staged.block.rows) && false {`.
- **read/write beyond grant**: An accept naming the rows hash from before an edit is refused as hash differs. Guard: `tests/gate/main.rs::sentences::an_accept_with_the_rows_hash_from_before_an_edit_is_refused`. Break: in `src/body/mod.rs`, `accept`, `if s.rows_hash != args.rows_hash {` becomes `if false && s.rows_hash != args.rows_hash {`.

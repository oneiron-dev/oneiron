# compliance: notes of the first build and of the three mend runs after its second readings

- Lines of Rust: 1,873 of code (`src/` without `src/tests.rs`), 1,226 of tests (`src/tests.rs` and `tests/compliance/`).
- `cargo check -p pack-compliance` after a one-line edit: 0.43 s; `cargo test -p pack-compliance`: 2.3 s (39 tests:
  23 pure, 4 of them properties, and 16 in a vault, one of them the test of the open door COMP-CC3),
  `tools/crate_seconds.sh pack-compliance` once (the median of three checks) on the builders' machine after the
  third mend run; the run before measured 0.37 to 1.24 s and 3.2 to 12.2 s over eight runs under other builds.
  The crate holds 3,099 lines of Rust by the budget's count.
- The judge and the coverage read the rows in force alone: one scan of the pack's own table and no record of
  Memory's. `compliance.rules.read`, a change and a verification read one record for each stored rule besides.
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
| 2 | a governed send with no basis is held; an unmarked one goes on | NOT PASSED | G79, G87, G91 (the outcomes alone: `the_hook_goes_on_with_no_note_when_no_receiver_is_governed_and_asks_naming_each_failed_row_when_one_fails`) |
| 3 | looser via tighten refused; via loosen only after the Owner's yes; tighter at once | PART: its three clauses are proved; ONE DOOR BESIDE THEM IS OPEN (COMP-CC3), narrowed by the third mend run to the member's OWN row: a member who tightened takes his own tightening back with the core's `memory.delete_own`, with no loosen and no Owner's yes; a row the Owner or another writer put stands and binds (`comp_cc3_today_a_member_tightens_and_refreshes_beside_the_owners_row_and_the_cores_memory_delete_own_takes_back_only_the_members_own_row`) | `a_looser_row_through_tighten_is_refused_a_tighter_row_lands_at_once_and_a_looser_row_is_in_force_only_after_the_owners_loosen`: a member with no power is refused; a member the Owner gave `compliance.rules.loosen` (the core's `grant.give`, the Owner's own call) is HELD, the looser row is in force nowhere while it waits, and it is in force after the Owner's yes and the ticks |
| 4 | a stale row makes the hook ask; after verify the send passes | NOT PASSED | G79, G87 for the hook; the judge's half: `a_row_older_than_compliance_verified_max_age_secs_makes_judge_ask_and_after_rules_verify_the_same_judgement_passes`, and that nothing but verify ends the ask: `a_member_cannot_make_a_stale_row_fresh_through_tighten_and_only_rules_verify_moves_a_rows_verification` |
| 5 | a held send survives close, reopen, tick; judged by the newer row | NOT PASSED | G79, G91 |
| 6 | unknown place judged by `compliance.strict_place` | PASSED | `a_receiver_of_unknown_place_is_judged_by_the_rows_of_compliance_strict_place_not_refused` |
| 7 | a second reader reads no governed, basis or place claim | PASSED for a person's entity of Memory; the core's contact (G87) is not built | `a_reader_with_no_power_at_a_persons_place_reads_no_governed_basis_or_place_claim_and_an_erase_of_the_person_or_of_the_evidence_takes_the_claims` |
| 8 | erase a contact or an evidence row: the claims go in the erase's commit, and the next governed send asks | PART | PROVED, in the same test: the erase of the evidence row takes the basis that rests on it; the erase of the person takes every claim about it AT THE TICK THAT LANDS THE ERASE (after the Owner's confirm the vault is ticked one tick at a time, and at no tick is the person gone while a claim about it is stored); no stored row keeps a claim's words. NOT PASSED: "the next governed send asks" (G79, G91: the hook judges no receiver). The person is an entity of Memory, not the core's contact (G87) |
| 9 | the losses: none of the four; no send, spend, login or Grant; its pass replaces neither the sender's Grant, nor the stop, nor Check-in | PART | PROVED: `the_losses_the_declaration_names_no_effect_that_sends_or_spends_no_login_and_no_grant` (the declaration), `the_body_calls_no_send_verb_no_other_verb_and_no_port`, and in a vault with `mail` in the build `a_send_that_passes_the_hook_is_still_refused_without_the_senders_power_and_is_asked_and_held_as_it_is_without_this_pack` (the sender's Grant and Check-in). NOT PROVED: that the hook RAN before that send (COMP-CC2). The test counts the Gate's "left out" notes on the measurement rows and finds none that names this hook, but it does not show that a measurement row of this send exists, so the absence proves nothing; a hook that ran and went on leaves no row of its own. NOT PROVED: "the stop": no test stops a vault and sends |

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
| who is bound and the facts of a send: `campaign/compliance/hydrate.rs` 489 | REWRITE | 489 | the four claim verbs; the tie from a send to the person waits (G79, G87) |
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
- WHAT DECIDES A SEND is the row in force, a row of the pack's own table `compliance.rule_in_force`, which only the
  pack's verbs write (the lead's ruling after the second reading of the mend run; the run before kept the whole
  rule in a Record, and a member could take a rule out of force by archiving that record with Memory's own verb).
  The row holds the rule's identity, its version, `verified_at` and every field the judge reads (the exemption, the
  basis requirement, the exemption's evidence, the prohibited list sources): tokens, states, numbers and moments,
  no free text (a list source and a legal form must be a token: at most 64 lower-case letters, digits and `_`).
  It is keyed by the Scope place and the identity: found by rows, never by an order of arrival.
- THE WORDS of a rule (the requirement, the penalty note, the source's citation and address) are a Record of
  Memory's of kind `compliance.rule`, named by its id from the row in force: the core's search finds it and an
  erase reaches it with this body switched off. `compliance.judge` and `compliance.coverage` read no record.
- A record that does not show (archived, deleted, erased, withheld from the reader) changes NO verdict: the rule
  stays in force. `compliance.rules.read` answers such a rule with its words empty and names it in
  `Rules.words_not_shown`. Proved in a vault: a member archives a rule's record with the core's verb and the
  verdicts are the same; Memory's archive and delete asked with the key of the row in force itself change none
  for a row the member did not write (a row the member wrote: the open door COMP-CC3, under "What a member can do
  past the Owner").
- A rule whose words do not show blocks no change of ANOTHER rule: a change and a verification validate the rows
  they write (and the cover of the set that would be in force), never the words of a row they do not write.
  Proved in the same test: with one rule's record archived, another rule at the place is refreshed and verified.
- A row whose words do not show cannot be ordered against (its requirement is not read): `compliance.rules.tighten`
  refuses to replace it (`compliance.not_tighter`), `compliance.rules.verify` refuses it and names the way
  (restore the record, or `compliance.rules.loosen`), and the Owner's loosen replaces it with the next version.
- STRICTEST WINS ACROSS PLACES: of one identity the rows stored at the act's place and at every wider place bind
  TOGETHER (each is judged, each named once), so a row at a narrow place adds strictness there and never hides a
  wider row. A change, a verification and the direction test are held against the NEAREST row of an identity.
- ONLY THE ROWS A CHANGE NAMES ARE STORED, at the act's place. The shipped seed's row of an identity is in force
  wherever no stored row of that identity stands on the way out from the act's place (the old rule, "the seed is
  the active pack only while the vault holds none", kept identity by identity; G93 lands the seed at the install).
  A shipped row sent as it stands is stored (that is how a person lands the seed today); a stored row sent again as
  it stands writes nothing.
- A change and a verify each write a NEW record that names the record it replaces (the one of the row at the same
  place) as its source when that record shows. So an erase of the FIRST record of a rule at a place takes the words
  of every later revision made while its records showed (proved); an erase of a later record leaves the earlier
  revisions' words in their own records, and a record written after its predecessor stopped showing is a chain of
  its own. To take a rule's words out whole: erase its first record; the search finds what is left.
- A record's id is made from its place, the rule's identity, version and `verified_at`, and the id of the record it
  replaces, never from its words (the core refuses an id made from content). The row in force outlives its record,
  so a rule put again after an erase or an archive of its record always names the id it replaces: no id is used twice.
- A row that replaces a row in force carries that row's version plus one (the old `amend.rs` rule that a change
  advances the version, and the `prior_version` binding of `contracts.rs`: a change written against an older row
  carries a version that is no longer the next, and is refused). A row sent again as it stands writes nothing.
- A row's verification (`verified_at`, its source) is moved by `compliance.rules.verify` only. Tighten and loosen
  refuse a replacing row whose verification differs from the row in force, and a new row dated after the act:
  no member makes a stale row fresh. The refusal names the verb that moves it.
- A row whose place or channel is not in normal form (`eu/de`, `Email`) is refused: it would never bind.
- One map by a rule's reference per act replaces the searches of all rows per changed row, and one grouping of the
  rows by place (`judge::ByPlace`) serves the direction test's lanes and every receiver of one `compliance.judge`.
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
- Today no receiver is known to be governed, so the hook goes on; a frame that does not read asks. A body decodes
  a claim it reads now (the claim verbs do), but the frame holds addresses, and nothing ties an address to the
  person a claim is about (G79, G87).
- The Grant the pack asks for itself names `mail.message.send`, because the core runs a blocking hook only for an
  act its pack's own Grant reaches (and refuses the install of a blocking hook whose pack does not ask the verb's
  power). The pack sends nothing: no code of it calls a send. One test asserts that the body calls no send verb,
  no other verb and no port. For Memory it asks `memory.read` alone: a claim is withdrawn by Memory's own move
  (`MemoryCalls::withdraw_claim`) inside the caller's act, so the pack's Grant names nothing that writes (the
  brief's section 2), and the body calls no verb of the core.
- The send verbs need declare nothing for it. `crm` marks whom it works with `compliance.governed.mark`
  (`worked_by: "crm"`).
- `compliance.complaint_pause_ppm` is declared here and read by `crm` alone: nothing in this pack reads it, and the
  hook does not ask at it. The old bound (at most 1,000,000 for each million sends, old
  `campaign/compliance/pack_store.rs`) is refused where the value is read, in `crm`: a key declares no range.

## The names others lean on

What another pack sends or reads (the judge's forms, `BasisValue`, `PlaceValue`), and the names of the kinds, is written
once, in the crate `forms-compliance`, where a field or a case is added at the end and the bytes from before stay in
`kept_bytes.tsv`. See `src/lib.rs` (every name) and `src/forms.rs` (every form): the verbs `compliance.judge` (`JudgeArgs` to
`Verdicts`), `compliance.rules.read`, `compliance.coverage`, `compliance.rules.tighten`, `.loosen` (`RulesChange` to
`Changed`), `compliance.rules.verify` (`VerifyArgs` of `RowVerification` to `Verified`), `compliance.governed.mark` (`MarkArgs`),
`.unmark` (`UnmarkArgs`: the subject and the claim `mark` answered), `compliance.basis.put` (`BasisArgs`), `compliance.place.observe` (`PlaceArgs`), each to
`Claimed`; the Grant the pack asks for itself: `memory.read` (the claims it reads) and `mail.message.send` (so that the Gate runs the hook; never called), nothing that writes; the word `compliance.no_such_claim`; the kind `compliance.rule` (a Record of Memory's: a rule's words, `RuleWords`) and the kind and table `compliance.rule_in_force` (`RuleInForce`: what decides a send, no words); `Rules.words_not_shown`; the claim kinds `compliance.governed`, `compliance.basis`, `compliance.place` with JSON values
`GovernedValue`, `BasisValue`, `PlaceValue`; the key `compliance.complaint_pause_ppm`.

## What stays after an erase

An erase of a rule's first record takes its words and those of every later revision that named it, from the record
and from the core's search (proved by a scan of every stored row, with the pack switched off). The row in force
that named the record STAYS, and the rule stays in force: the row holds the identity, a version, a moment, states
and tokens, and no word of the requirement, the penalty note or the source. A rule is taken out of force or
replaced by the pack's verbs only (`compliance.rules.loosen`). The claims are Memory's and go with their subject
and their sources by Memory's rules: proved for a person's entity (at the tick that lands the erase) and for an
evidence row, with a scan of every stored row for a claim's words (G87 for the core's contact). The pack keeps no
other row.

## The claims

- One standing claim per person and WORKER for `compliance.governed` (two packs that work one person hold two
  marks; a person is governed while any stands; a second pack's mark or unmark leaves the first one's standing),
  and per person and channel for `compliance.basis`: the same value again writes nothing and answers the standing claim's id; a changed value
  withdraws the standing claim (Memory's own move, in the same act and batch) and states the new one.
  `compliance.place` observations add up: the newest decides.
- `compliance.governed.unmark` withdraws only a believed claim of kind `compliance.governed` on the person named,
  read through the act's view, and only for the mark's own writer or for the pack its `worked_by` names, acting
  as itself (`ActContext::is_own_act_of`). Who calls is the writer the Gate proved (`MemoryCalls::writer`), never
  a word of the input. Anything else answers `compliance.no_such_claim`. Proved in a vault: a second member
  unmarks neither a first member's mark nor the Owner's. NOT PROVED by a door: the leg of the pack named in
  `worked_by` (no second pack with a job of its own is in the test build). NOT BUILT: an Owner's unmark of
  another writer's mark through this verb: a body is not told that its caller is an Owner (COMP-CC4), so today
  the Owner's unmark of a member's mark answers `compliance.no_such_claim` too (asserted, to turn red when the
  core tells the body); Memory's own `memory.withdraw_claim` is the Owner's road, not tried in a vault here.
- The writer of a claim and of a rule's record is the writer the Gate proved (`MemoryCalls::writer`). A human's
  claim is recorded as the person's statement; an agent's, a machine's or a pack's as inferred (no test in a
  vault: see "Not done").
- The undo each verb names: `mark` by `unmark`, `unmark` by `mark`, `basis.put` and `place.observe` by
  `memory.withdraw_claim`. That undo closes the NEW claim; it does not bring back a standing basis the put withdrew.

## What a member can do past the Owner

- ONE ROW IN FORCE PER WRITER (the third mend run). The row in force of a rule at a place is stored under the
  rule's identity AND the writer the Gate proved (`rule_row_id(place, rule, writer)`). A tighten, a refresh or a
  verification writes the caller's own row and never another writer's: that row and its stamp stay as they were.
  Every stored row of an identity binds (strictest wins, at the place and at every wider place). A change is
  held against the latest version at the nearest place, whoever wrote it, and carries the next version. A row
  verified again by another writer (the same rule, a later verification) is read at the later verification. A
  loosen, which an Owner's yes carries, takes the other writers' rows of the rule AT ITS OWN PLACE away in its
  batch, so the looser row is the one in force there; a wider place's row binds as before.
- AN OPEN DOOR, NARROWED (COMP-CC3, filed as a door of the core, not closed). The core's `memory.delete_own`
  deletes any row its caller's act wrote, also a row of this pack's own table, and a member's role holds that
  power. With one row per writer it takes from a member only the row that member added: a member who tightened
  takes his OWN tightening back with no `compliance.rules.loosen` and no Owner's yes, and what stood before he
  came (the Owner's row, another writer's, the shipped row) is in force as it was. The pack cannot refuse the
  core's verb. The test
  `comp_cc3_today_a_member_tightens_and_refreshes_beside_the_owners_row_and_the_cores_memory_delete_own_takes_back_only_the_members_own_row`
  proves that the Owner's row and its stamp outlive a member's tighten, refresh and delete_own, that judge then
  answers as before the member came, and shows what the core answers TODAY for the member's own row (that one
  assertion turns red the day the door is closed).
- A row stored only at a WIDER place binds from there: a verification or a looser row asked at a narrower place
  would write a copy and change no verdict, so both are refused (`compliance.no_such_rule`, the reason names the
  way: at the place the row is stored at). A tighter row at the narrower place lands, as before.
- Two writers who each put the next version of a rule from the same read both land (each batch expects only its
  own key absent): two rows of one version stand side by side and both bind. Nothing loosens; `rules.read`
  answers both.
- What a member can NOT do (proved): take a rule out of force by archiving, deleting or erasing its record; by
  Memory's archive or delete of the row in force; by `memory.delete_own` of a row someone else's act wrote; make a
  stale row fresh; land a looser row; replace a row whose words do not show.
- What a member CAN do, by design: tighten; mark and unmark a person; archive a rule's record, which stops that
  rule from being verified until the Owner restores the record or replaces the row (the rule then goes stale and
  asks: it fails closed).

## Not done, and why

- The hook's and the judge's read of the governed, basis and place claims: a body decodes a claim now
  (`standing_claims` in `src/body.rs`), but the hook is handed addresses and `compliance.judge` is handed facts,
  and neither names the person a claim is about (G79, G87). Its ask as the Gate's wait: G91.
- "The next governed send asks" after an erase (sentence 8), and "the stop" (sentence 9): not proved, see the gate.
- No verb removes a rule: the Owner replaces one through `compliance.rules.loosen`. Memory's delete or erase of a
  rule's record removes its words and leaves the rule in force.
- An AGENT's call of a claim verb is not proved in a vault. Tried in this run: an agent let in as a member of the
  place calls `compliance.governed.mark` and is held, but the Owner's list of open asks shows no ask for that held
  act, so nothing confirms it and no claim is written; the same call again is held again. Whether that is the
  core's rule for an agent or a fault is a line for the lead. So the path "an agent's claim is written as
  inferred" (the proved writer's class) has no test; nor has a machine's or a pack's call: no pack calls the verb.
- The seed is read once for every call that reads the rows in force (it fills the identities no stored row names);
  its cost was not measured.
- The seed in the build decides for identities with no stored row, so a new build's seed changes those verdicts
  until G93 lands the seed as rows at the install.
- COMP-CC1 (the input form of `memory.withdraw_claim`) is no longer needed: the body calls no verb.
- No outside service: the pack has no wire and no stand-in.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A send whose frame cannot be read asks before sending and never passes compliance in silence. Guard: `tests::a_send_whose_frame_cannot_be_read_asks_before_sending_and_never_passes_in_silence`. Break: in `src/body.rs`, `hook`, `return Ok(vec![HookOutcome::Ask { question: format!("compliance cannot read the receivers of {}; send it anyway?", point.verb) }]);` becomes `return Ok(vec![HookOutcome::Continue]);`.
- **read/write beyond grant**: Only a tightening or refresh lands through compliance.rules.tighten; a looser row takes compliance.rules.loosen with an Owner's yes. Guard: `tests/compliance/main.rs::gate::a_looser_row_through_tighten_is_refused`. Break: in `src/body.rs`, `change`, `if name == &verbs::RULES_TIGHTEN && class == ChangeClass::LooseningOrUnordered {` becomes `if false && name == &verbs::RULES_TIGHTEN && class == ChangeClass::LooseningOrUnordered {`.
- **read/write beyond grant**: compliance.governed.unmark withdraws only a mark its own writer made or a mark of the pack it works for. Guard: `tests/compliance/main.rs::claims::compliance_governed_unmark_withdraws_only_a_mark_its_own_writer_made`. Break: in `src/body.rs`, `unmark`, `body.writer.id == by.writer.id || works(body)` becomes `true || works(body)`.

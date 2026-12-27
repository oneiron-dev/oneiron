# core-checkin: the builder's notes (notion 17, Check-in)

cut-tests-only | ORDER | light | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used: `arrives_with_a_pack`, `quorum_of`. A line below that names one tells how it was; the code stands in the history at 461504815.

Need G2, a heard change reaches a body, with the mends of need G1 (the second core wave, Tue 1 Dec 2026). Three numbers now (`RUNS=3 JOBS=5 tools/crate_seconds.sh core-checkin`, on the builders' host, other builders on the machine): `cargo check -p core-checkin` after a warm one-line edit **0.43 s** | `cargo test -p core-checkin` **1.01 s** | **5,565** lines of Rust. Added: the row of `checkin.class.standing_grant_work` in `act_classes()`; it accepts no proof, since no ask about an entry only the core calls is opened.

check_s: 0.67 | test_s: 1.34 | rust_lines: 5,553 (5,545 after the core wave's fifth run, 3,321 without the test files then; 5,468 and 3,283 after the core wave's fourth run; 5,363 and 3,276 after the core wave's third run; 5,236 and 3,279 after its second run; 4,575 and 3,007 after its first run; 4,217 and 2,847 before the core wave). Seconds from `tools/crate_seconds.sh` on a shared builder machine, 4 jobs, median of 3, not the measuring machine; the workspace's check after a one-line edit here: 1.61 s.
check_s: 1.32 | test_s: 1.77 | rust_lines: 5,555 (3,321 without the test files; 5,545 and 3,321 after the fifth run on the pack's own job; 5,468 and 3,283 after the core wave's fourth run; 5,363 and 3,276 after the core wave's third run; 5,236 and 3,279 after its second run; 4,575 and 3,007 after its first run; 4,217 and 2,847 before the core wave). Seconds from `tools/crate_seconds.sh` on a shared builder machine, 4 jobs, median of 3, not the measuring machine; the workspace's check after a one-line edit here: 3.20 s.

## Core wave, first run (1 Dec 2026): what changed

- t10-own-proof | CONTRACT-GAP | heavy | Card T10 built in `decide_with_guards`: an Owner's own act on a guarded effect other than world widening is held for ONE confirm on his own proof (`AskTo::OwnProof`, H, or K for an agent Owner), no ladder, no wait; his two exempt acts (his own guard off, his own export) go. With two or more Owners the veto window of a vault delete or an erase runs beside the confirm.
- t10-switches | CONTRACT-GAP | heavy | Each guard is a risky Setting `checkin.guard.<effect>` (Bool, on by default, `KeyDecl::risky()`); `guards_off` reads the values in force; switched off, the Owner's own act goes (`GoBasis::GuardOff`); a Grant of the Owner's that names a guard lets another actor act with no ask (`GoBasis::GuardGranted`); neither skips the veto window, which is a risky Setting of its own (`checkin.veto_window_ms`). An agent's widening of a world asks the people it affects by default, including when the agent is an Owner.
- t10-standin | CROSS-NOTION | heavy | `decide` models the trial with every guard but erase and agent world widening read as off for the Owner. The Gate calls `decide_with_guards` with the actual switches.
- t15-names | TABLE-GAP | heavy | The class and effect names are constants of the seam crate (`core_decls::checkin::{classes, effects}`, each with its one list); this crate re-exports them and its table names them.
- t15-reaches | CONTRACT-GAP | heavy | Check-in's side of the Gate's `reaches(input, state)`: `row_change_reaches` (an Owner's loosening of a guarded effect switches a security control off; a tightening reaches nothing: checkin-20) and `setting_change_reaches(mark, direction)` (a loosening of a risky key, "cannot tell" included; the handed-in list of checkin-28 is gone).
- join-payer | CROSS-NOTION | medium | The payer's rung takes the payer Line names to ask (`payer_to_ask` over `core_line::PayerVerdict`), before any hold exists; `LadderValues.pays` is that id. The answer's binding to the exact pending hold is the Gate's (the hold request in `Act.effect`).
- join-schedule | CROSS-NOTION | light | The three wait jobs declare `.at_its_subject()` in their declaration; a due row is read through `DueRow::from_row`; `DAY_MS` is the Schedule's.
- ck17 | CONTRACT-GAP | medium | The caller's cutoff is checked at admission: `open` lets an ask whose cutoff has already come go at once, asks nobody and arms nothing; at a climb `on_due` already looks at the cutoff first (CHOICE[C54]).
- ck19-ck24 | CONTRACT-GAP | medium | `receipt_of(&ask) -> AskReceipt`: what a receipt about an ask records (rungs, skipped rungs, the climb, reply, proof, how, the answerer's rung, the floor's version, times), with no person's id; an ask closed with no answer has no reply. Writing the receipt is the Gate's.
- room-add | CROSS-NOTION | light | Brief 18's "an agent's room add": rooms are a pack's notion; Check-in's part is the `member_add` class and the ask. The closed room's owners' rung and "from now on" are the rooms pack's.
- mode-copy | DOCS-DIFFER | light | Brief 18's COPY of the old `check_in/mode.rs` is a PORT: the meet is `core_scope::stricter` (one place), and the old wire tokens belonged to the old fan-out.
- ck23 | CONTRACT-GAP | medium | `erase_person(view, person)` gives the batch an erase joins, keeping decisions, times and the rungs' facts (the second run's point "scrub" says what stands where the person stood and which other rows go); the erase verb that joins this batch is the Gate's (Memory's erase).


## Core wave, second run (1 Dec 2026): what changed

- payer-rung | CONTRACT-GAP | heavy | The payer's own answer is a rung of its own, the first (`RungKind::Payer`: the payer alone, no wait that runs out, never left out because the payer lacks the act's power). On it only the payer is on a reached rung, so no Grantor answers first; the live "could do it itself" check is not asked of the payer; the answer is for the exact effect (CK-4); a yes climbs to the rest of the ladder and lands once (after it the payer is on no reached rung for the act); a no ends the ask; "stop asking" is refused (`checkin.payer_permits_on_the_line`: a payer's standing yes is Line's permission).
- payer-alone | CONTRACT-GAP | medium | `ask_the_payer(payer, class)` gives the plan for an act that would go by itself while Line says "ask the payer" (`AskTo::Payer`, one rung): the payer's yes settles it. On a ladder ask the payer's yes also settles when the payer stands on a later rung and could do the act itself (one answer of one person for one exact effect); a quorum and a delay window still want the ladder's own answer.
- payer-never | SILENT | light | A payer who is in the asker's lineage stays on the payer's rung and is refused at the answer (CK-2, `checkin.own_ask`): the ask waits for the asker's cutoff or a withdrawal, and nobody answers for the payer.
- row-change | CONTRACT-GAP | medium | `row_change_reaches(change, before)` takes the row as it stood: only an Owner's row of a guarded effect made looser than it stood (no row: the floor, always ask) reaches `security_control_off`; "never ask" to "ask when unsure" reaches nothing.
- scrub | CONTRACT-GAP | medium | `erase_person(view, person)` is Check-in's ONE batch for an erase. In each ask the person's id takes the ask's next free `erased_stand_in(ask, n)`, made from the ask and a count and never from the person: two erased voters stay two votes, and no two asks are linked. An answer the person passed on and that was not judged yet is deleted, and so is a mode row written for that person alone; a row the person wrote about others stays under a stand-in author (scrub-author).
- scrub-author | CONTRACT-GAP | medium | checkin-30: no page says what becomes of a mode row whose author is erased (an Owner's loosening, a policy holder's row, a parent's narrowing, a "stop asking"). Built in `mode.rs` `erase_person_from_rows`: the decision stays, written again under a stand-in author made from what the row is about and a count (never from the person; two rows of one erased person are not linked), and the row under the person's id is deleted. An erased Owner's loosening so stays in force until an Owner clears it; the other reading ends it with its author.
- opened | CONTRACT-GAP | light | `AskRow::opened() -> Opened` (`Waits`, `Held`, `LetGo`, `GoesAhead`) says what `open` did at once, for the caller that keeps the held act: `LetGo` is an ask already closed in the same batch, not one held until the tick.
- room-add | CROSS-NOTION | medium | The old `check_in/room_add.rs` (522 lines) is ported as `room_add.rs` (50 lines), values in: `room_add_reaches` (an agent's add with the earlier history reaches the widening of a world, so the people it affects are asked by default) and `closed_room_ask` (any add to a closed room asks the room's owners unless a person who owns it adds). Not brought: the door's own digest (the effect is the Gate's fingerprint of the held act), its own pending rows and spend (the one ask), the role cells (the role defaults), the walk-in (a Setting of the pack that keeps rooms). This replaces the first run's point "room-add".
- standing-yes | CROSS-NOTION | medium | The old engine's `bypass.rs` and `bypass_lifecycle.rs` (663 lines, in the folder of the standing yes) bring no code: by card T10 a standing yes is a Grant of the Owner's that names the guard, handed in call by call as `Guards.granted`. No bypass row, no second lifetime, no warning door of its own. The cases are one property over `decide_with_guards` (`tests_standing_yes.rs`). A Grant must name each guard, including world widening for agents.
- t10-widening | F30 | `checkin.guard.world_widening_by_agent` is the ninth risky Bool switch, on by default. When off, widening alone goes under `GuardOff` for an agent whether or not it is an Owner. The switch lifts only the widening guard, not an independent ask, another guard or the veto window. As with the other guards, the Owner can also name it in a Grant or a scoped loosening row.
- guards-values | ORDER | light | `guards_off_in(&BTreeMap<Name, Value>)` stands beside `guards_off` (which takes a getter): the Gate hands the values it read.
- stored-reads | TYPE-GAP | light | This crate calls no `postcard::from_bytes` and no `rmp_serde::from_slice`: every stored row is read through the Store's `Row::read`. `mode_row_id` encodes a row's parts with `postcard::to_allocvec` for the id only.
- meters | ORDER | light | Where a stopwatch or a counter will hang: `decide_with_guards` (decisions by outcome and basis), `open` (asks by kind and by `Opened`), `answer` (answers by outcome, refusals by word, the payer's yes that climbs), `on_due` (climbs, holds, let-gos, windows passed), `ladder_with_waits` (rungs skipped), `spend` (goes spent, stale spends), `erase_person` (asks rewritten, rows deleted).


## Core wave, third run (1 Dec 2026): what changed

- old-fix | ORDER | medium | Every id of brief 18's table of old-fix properties now has a test that names it or a line below. New tests in `tests_old_fix.rs`: CK13, CK16, CK18, CK30. CK14, CK20, CK28 and CK29 are named in the doc comments of the tests that already held them.
- payer-later-rung | CONTRACT-GAP | light | A payer who also stands on a later rung settles the whole ask with one yes only when, live, the payer could do the act itself; otherwise the yes moves the ask past the payer's rung (`a_payer_on_a_later_rung_settles_with_one_yes_only_when_it_could_do_the_act_itself`).
- one-place | ORDER | light | An ask about a person's own data is built by `always_ask` (one plan builder); the erase's mode-row edits go through `row_write`, the one writer behind `write_row`.
- fixtures | DOCS-DIFFER | light | Test fixtures name people by role (`holder1`, `owner1`, `lead1`, ...), not by personal names. No test name changed.

## Core wave, fourth run (1 Dec 2026): what changed

- t10-own-export | CONTRACT-GAP | heavy | Card T10 ("Two of the Owner's own acts take no confirm: switching off his own guard and his own export"; step 3, 1.13: his export is held back by no policy row). `decide_with_guards` reads `Act.owner_own` BEFORE the guards and the mode, for the proved Owner alone: his own export goes (`GoBasis::OwnerOwnAct(OwnExport)`, the receipt's basis) when it reaches no guarded effect or only "secrets out in bulk"; his guard off goes as before. The plain export reaches no guarded effect, so the Gate must mark it itself: it sets `owner_own` from a value, not from the guarded effects alone (`tests_owner_export.rs`). A member's export, even marked, goes by the mode; the Owner's export of another person's data is decided as without the mark, by that person's own ask (CK-9), which is stricter than the mode.
- ck13-gate-half | ORDER | light | The CK13 test now joins a stand-in held-act row to the ask's batch and checks one commit stamp for both. The Gate's half (its real held row joined to this batch) is the Gate's test (`core-gate` `call/tests.rs`, `ga_4_a_held_act_is_admitted_once_and_the_second_resume_is_refused`: compare the stamps of `gate.held` and `checkin.ask`).
- one-writer | ORDER | light | The standing row of "approve and stop asking" is written through `write_row`, the one writer of a mode row.

## Core wave, fifth run (1 Dec 2026): a pack's own job and the ask

- t13-standing-grant | CONTRACT-GAP | heavy | Card T13 ("A job under the pack's Grant does reversible work with no ask, and tells") and ruling B50 are a DEFAULT of the mode, in the one composition: `mode_in_force_under_standing_grant` starts a pack's reversible work at NeverAsk (`Start::StandingGrant`) where a pack, which has no role, had "no default"; a policy holder's row at the vault takes the default's place, a narrowing row narrows it, the floor of a guarded effect stands above it. `decide_with_guards` answers `GoBasis::StandingGrant` when that default is the reason, and `GoBasis::NeverAsk` with the rows when a loosening row is. The Gate says when an act is the pack's under its standing Grant (a firing of its own job, its entry hearing its own send); Check-in decides.
- t13-reversible | CONTRACT-GAP | heavy | CORRECTED in the sixth run: "reversible work" under a pack's standing Grant is the class `checkin.class.reversible_work`, no guarded effect, and a verb that does NOT declare its work one-way (`Undo::OneWay`, `Undo::OneWayOnceSent`). `Unstated` is covered, as it is for a Member under the role's default: "an unstated undo holds on silence" (DESIGN.md 3.7) says what silence does to an ask, not whether one is opened. The fifth run asked for a STATED undo, and two declarations named themselves as their own undo to pass; both say their honest undo again.
- t13-basis-row | TYPE-GAP | medium | A policy holder's row at the vault that makes the mode NeverAsk is named as the basis (`GoBasis::NeverAskByRow`), for a person's act as for a pack's; a loosening row stays in `GoBasis::NeverAsk.bypassed_by`. No receipt carries a `GoBasis` yet: the Gate reads it nowhere after the judgement.
- t13-tells | CONTRACT-GAP | medium | "And tells": the design's chapter on reports ("done, with a receipt and a notice") and its fold on B50 ("always tell") mean a notice beside the receipt. Check-in builds none for an act that went; its notices are for asks.

## Brief 18's fifth run on this crate (1 Dec 2026): tests and notes only

- ck13-batch | ORDER | light | The CK13 test no longer joins a stand-in held-act row and compares stamps (that held by the test's own vault, whatever Check-in's code did). It asserts on the batch `open` returns; the one commit is the Gate's test (line under "Old-fix properties").
- t10-export-tests | ORDER | light | The Owner's export test is renamed `the_owners_own_export_goes_as_his_own_act_whatever_his_mode_rows_say` (it checks the decision's basis, not a receipt; not a baseline test), runs every mode also narrowed by a row of his, and states the built reading of the point checkin-29: an AI Owner's plain export goes the same way.

## Row checkin-reversible-work-never-asks (22 Dec 2026): a person with no role

- no-role-reversible | CONTRACT-GAP | heavy | An agent let in with its powers by name (no role, no mode row) was asked before every act, because a role with no cell read AlwaysAsk. `mode_in_force` starts a PERSON with no cell (an agent or a human) at NeverAsk for ordinary reversible work (`Start::ReversibleWork`): the class reversible work, of a verb that does not say its work is one-way, reaching no guarded effect. It is a default like a role's: a policy holder's row at the vault takes its place, a narrowing row narrows it. Every other act of such a person starts at AlwaysAsk as before (`tests_reversible_work.rs`).
- no-role-whose | ORDER | medium | The default speaks for a person's own work alone. The Gate hands a machine, and a pack outside its standing Grant, as an agent with no role (gate-g3-15), and Check-in cannot see that a pack declared an effect guarded (checkin-14): for these three the Gate asks `mode_in_force_by_row_or_role`, which starts at AlwaysAsk. Who may answer the ask of another (`ladder::may_answer`) is read the same way, so a holder with no role stands on no rung before the Owner's.

## Old-fix properties

Brief 18's table ("The properties your tests must hold"), one line per id: the test that holds it, or why it fell away.

- CK1: `ck_1_two_answers_at_once_one_lands`.
- CK2: `ck_2_nobody_settles_their_own_ask`.
- CK3: `ck_3_silence_is_never_a_yes`, `a_window_alone_ends_by_its_proof_and_an_objection_has_no_end`.
- CK4: `ck_4_an_answer_for_another_effect_is_refused`, `the_payers_own_answer_is_a_rung_that_only_the_payer_answers`.
- CK5: `ck_5_a_go_is_spent_once_by_the_gate`.
- CK6: `ck_6_a_settlement_copied_to_another_machine_is_never_spent_there`, `ck_7_an_ask_does_not_supply_a_missing_power`.
- CK7: `ck_8_a_held_ask_stays_answerable_and_ends_nothing`.
- CK8: `ck_12_a_withdrawn_ask_allows_nothing`, `a_new_ask_for_the_same_slot_replaces_the_old`.
- CK9: `a_quorum_is_counted_against_the_live_holders`, `an_answer_by_someone_not_on_the_rung_is_refused`.
- CK10: `ck_11_an_ask_is_decided_on_its_one_machine`; the check of a key's signature over the effect digest is the Gate's (Secret is not a lean of Check-in).
- CK11: `ck_10_a_second_answer_changes_nothing` (a refusal writes nothing and keeps the verdict).
- CK12: `an_act_that_asks_lands_in_three_commits_when_its_markers_clear_with_the_act`.
- CK13: `an_ask_and_its_binding_to_the_held_act_land_in_one_batch`. Check-in's half is "the ask's batch names the held act": the test asserts on the batch `open` returns (it writes nothing itself; the ask's row, keyed by `ask_id` of the held act and naming the held act and its exact effect, expected absent; the notice it owes, in the same batch). The one commit of that batch with the Gate's own held-act row is the Gate's half: `core-gate` `src/call/tests.rs`, `ga_4_a_held_act_is_admitted_once_and_the_second_resume_is_refused`, which today checks only that the ask's row exists; it proves the one commit once it compares the stamps of the `gate.held` row and the `checkin.ask` row. Until then CK13's one commit is OPEN.
- CK14: `no_answer_from_the_model_is_unsure_which_asks`, `ck_8_a_held_ask_stays_answerable_and_ends_nothing`.
- CK15: `a_retried_open_of_the_same_act_opens_no_second_ask`, `a_new_ask_for_the_same_slot_replaces_the_old`.
- CK16: `an_asks_times_stay_as_they_happened_and_its_wait_moves_only_later`.
- CK17: `an_ask_whose_cutoff_has_come_at_admission_is_let_go_and_asks_nobody`; cutting off non-durable reads at the deadline is the Gate's (harness H8).
- CK18: `a_decided_verdict_stays_when_its_notice_fails_and_its_waits_run_out`. An answer carries no optional note in this crate's form, so nothing of a note can change a verdict. The optional-note mechanism of the old code is gone; a failed notice is the notifier's `NotSent` and moves no verdict. A failing notifier through the Gate while the ask is open is the Gate's test.
- CK19: `an_asks_receipt_records_what_was_observed_by_role_and_no_persons_id`.
- CK20: `ck_4_an_answer_for_another_effect_is_refused`, `ck_5_a_go_is_spent_once_by_the_gate`.
- CK21: `the_list_of_open_asks_holds_every_waiting_ask_and_no_closed_one`, `the_list_of_open_asks_holds_a_held_ask_beside_an_open_one`.
- CK22: `the_list_of_open_asks_holds_a_held_ask_beside_an_open_one`; counts and order of a paged list are the Gate's narrowed view (Check-in has no page).
- CK23: `an_erase_keeps_distinct_votes_distinct_and_leaves_no_row_that_speaks_for_the_person`, `an_erase_keeps_a_row_the_person_wrote_about_others_under_a_stand_in_author`.
- CK24: `an_asks_receipt_records_what_was_observed_by_role_and_no_persons_id`.
- CK25: fell away: the mechanism no longer exists. An off-record ask has no form in the design (draft.md chapter 17: an ask is a row of the Store, decided on one machine); Check-in keeps no conversation content of its own to drop.
- CK26: `the_models_question_keeps_every_named_input`.
- CK27: `a_notice_tells_only_the_rung_the_ask_stands_on`; evidence beyond the class and the effect's fingerprint is not in Check-in's rows.
- CK28: `the_ladder_goes_in_order_and_skips_who_would_ask` (a rung left out is named in `skipped`), `the_payers_own_answer_is_a_rung_that_only_the_payer_answers` (the payer's rung is never left out).
- CK29: `the_strictest_mode_wins_along_the_chain`, `an_agents_loosening_of_a_row_asks`. A child's own narrower ladder fell away as a form (the design changed): a parent narrows a child by a mode row, and the strictest row along the chain wins.
- CK30: `the_core_names_the_ask_and_the_caller_hands_only_what_is_asked`.

Builder: Claude Opus 5.5, wave 2, Sun 29 Nov 2026. Copy: `build/w2/checkin/core`. Read: DESIGN.md 3.7, 4.3 item 9, part 5;
step 2 parts 3.5, 4.2 to 4.4, 5.1 row 17, choices 24 and 25; step 3 1.15 in full, 1.8 (the pass), 1.17 (GA-4, GA-9), 1.19;
ARCH-0082 whole (modes, ladder, waits, no answer, changing, composing, act table, role defaults, catastrophe floor, owner's own
acts); ARCH-0076 `#ask`, `#ask-a-person`; LIFT-MAP 10.

## Built

- **The modes and the rows** (`mode.rs`). `Mode` (NeverAsk < AskWhenUnsure < AlwaysAsk, `Ranked` with the strict end high, so
  `core_scope::stricter` is the page's "strictest wins"). `ModeRow` (table `checkin.mode_row`): a `Subject` (an act class, or a
  declared effect), a place (`core_grant::Reach`), `Whom` (everyone, a role, a person), the mode, and an `Author` that fixes how it
  composes: a policy holder's row at the vault about a class takes the place of the role's default; every other row narrows; an
  Owner's loosening row (the bypass grant) at one project or thread may loosen, a guarded act too; a stop-asking row is rung 0 and
  no mode. `RoleDefaults` with `shipped_role_defaults()` read cell by cell from `#role-defaults`. `mode_in_force` is the one
  composition (`#composing`): default, vault row, nested narrowing along the `ParentChain` handed in, the strictest wins, an
  unreadable row is AlwaysAsk, then the floor. `judge_row_change` is `#changing` as a function (lands, asks as a proposal, refused):
  tightening one's own or a child's row is free; loosening one's own row is a proposal; a policy holder's row lands, but an
  agent's loosening asks (DESIGN.md 5); only an Owner writes a loosening row, never at the vault;
  a policy holder cannot loosen a guarded act at all. `write_row` gives the batch, expecting the row as read.
- **The guarded acts bound to the effect** (`act.rs`). `GuardedEffect`: the nine of the floor, each with a declared name under
  `checkin.effect.*`, `FLOOR_VERSION = 1`, the two that arrive with a pack (signing, the protected ref), and one risky switch
  per effect. An `Act` carries the declared names of the effects it can reach; a row about an effect is met by every act that reaches
  it, whatever its class or verb (test `a_guarded_act_asks_whatever_verb_reaches_it`). `undeclared_guarded` is the Gate's check
  at commit that a verb reached no guarded effect it did not declare. `ActClassDecl` and `act_classes()`: the page's act table
  (accepted proofs H, K, Q; the veto window with two Owners; the statutory skip; the model's use). `Undo` (the verb's undo class).
- **The decision** (`decide.rs`): `decide(&DecideIn) -> Decision` (go with its basis, ask with an `AskPlan`, refuse). In order:
  Grant's verdict (CK-7: a no is returned as Grant's refusal); a read never waits (GA-8); a person's own data (go for that person
  or under their standing yes, else ask only them); an agent's widening of a world asks the people it affects by default; the Owner
  on a guarded act: his own two acts go, deleting the vault or erasing with two or more Owners waits out the veto window, anything
  else is his own proof (SECOND PASS: his erase is now held for his own confirm, see "Second pass"); then the floor is held again (a mode handed in cannot loosen a guarded act); the window; NeverAsk goes;
  rung 0 (a standing row) goes; AlwaysAsk asks; AskWhenUnsure goes only on a "sure" from the model where the class lets the model
  count, else asks. Silence: go ahead with an undo only for an undoable act asked when unsure; otherwise hold. The proof wanted
  never contains the model's judgement.
- **The ladder** (`ladder.rs`): `ladder(to, values, ...)` from values handed in: grantor (`SpawnParent.parent`, the person behind
  a companion), the payer of a hold (`HoldSummary.payer`), the project's lead, its board (`Seats`), the holders of the power
  (`holders_of_power` over `&GrantPart` with Grant's own `judge_with`), the Owners. Every person is put through `may_answer`
  ("a holder may answer only what it could do itself without asking": holds the power and its own mode is NeverAsk; an Owner
  always may); nobody in the asker's lineage or forks, nobody twice; an empty rung is skipped and named in `skipped`. A person's
  own data: one rung, that person, no wait. An agent's widening: the affected people, no wait. A veto window: the other Owners.
- **Table 1.15** as `ASK_LIFE` (its 16 rows in order, then 15 marked rows, TRIAL checkin-3), `AskState`, `AskMove`, `INVARIANTS`
  CK-1 to CK-12. Every move calls `ASK_LIFE.go`. The ask row `AskRow` (table `checkin.ask`): the act as judged (with the exact
  effect: the fingerprint of the held act's frozen input), the asker stamped by the Gate, who never answers, the rungs fixed at
  opening, the proof wanted, the rung and the ends of its waits, the cutoff, the window and its objections, the votes not yet
  settled, the one settlement, the act a go is bound to, the closing word, the one deciding machine.
- **The moves** (`ask.rs`), each answering a `Batch`: `open` (expects no row; replaces an open ask of the same asker and slot in
  the same batch; arms the rung's, the cutoff's and the window's due rows with `core_schedule::arm`; a ladder empty at once holds or
  goes ahead), `on_due` (the Gate's `tick`: the cutoff first, then the window, then the rung, CHOICE C54; climb or hold or go ahead;
  never a yes), `give_more_time` (only longer), `answer` (CK-11, CK-10, CK-12, CK-4, CK-2, a reached rung, "looked up again inside
  the write", the proof, no stop-asking on the floor; a quorum counted against the live holders; a go inside a window waits for it
  and stops the climb; a settlement disarms the waits and owes `checkin.settled`; stop-asking writes the rung-0 row), `withdraw`
  (any go not yet bound; a bound one is refused), `object` and `end_objection` (taken back, objector no longer an Owner, the live
  Owners agree; free only when the window has passed and no objection is live), and the Gate's `bind` and `spend`: each expects
  the ask exactly as read, so the Gate joins it to the effect's batch and the effect and the spent go land in one commit or not at
  all; of two spends from one moment the second is stale (CK-5, GA-9). `ask_of_due` maps a fired due row back to its ask.
- **Ports** (`port.rs`): `DecisionModel` with `TypedQuestion` (kind, the digest it is about, names of context, labels) and
  `TypedAnswer` (a label with a chance in thousandths, or abstain); `NoDecisionModel` abstains; `sureness` reads abstain, an error
  or a chance below the threshold as unsure; `sureness_question`. `Notifier` with `Notice`; `NoNotifier` sends nothing, and
  `open_asks(view, for_whom)` is the host's list. `notice(view, ask)` is what the Gate hands the notifier for a `checkin.notice`
  marker.
- **Data**: `kinds()` (the ask stays on one machine; an answer given elsewhere travels; the mode rows travel, `over_live: Live`),
  `jobs()` (three deadline jobs), `setting_keys()` (`checkin.rung_wait_ms` 24 h, `checkin.veto_window_ms` 7 days,
  `checkin.sure_at_permille`), `words()` (40), `purposes()`.
- **Tests**: 33, all pass. One per invariant: `ck_1_two_answers_at_once_one_lands`, `ck_2_...`, `ck_3_silence_is_never_a_yes`,
  `ck_4_an_answer_for_another_effect_is_refused`, `ck_5_a_go_is_spent_once_by_the_gate`, `ck_6_...`, `ck_7_...`, `ck_8_...`,
  `ck_9_...`, `ck_10_...`, `ck_11_...`, `ck_12_...`; and `a_rungs_wait_running_out_climbs_and_never_grants` (driven through
  Schedule's own `due`, `start`, `finish`, as the Gate's `tick` would), `ga_8_a_read_never_waits`, the floor, the carve-outs, the
  veto window with an objection, the ladder's order and skips, the model, the quorum, replace, the notifier.

## Not built as designed

- **checkin-1, the rows are Check-in's, not a Setting.** ARCH-0082 `#changing`: "A setting is one POLICY_MANIFEST row with the
  key `check_in`"; step 2 4.3 lists Setting among what Check-in reads and only asks and answers as its own rows. Built: rows of
  Check-in's own (`checkin.mode_row`). Why: the strictest of two modes is well defined in Setting (an `Int` under
  `LargerIsStricter` meets at the page's strictest, test `modes_as_a_setting_meet_at_the_stricter`), but the rest of the rule is
  not Setting's: (a) a mode is per act class and per role, and a key has one default, not one per role; (b) a Map of class to mode
  has no compare rule (`SubsetPerEntryIsStricter` reads an absent entry as "permits nothing", so a project row about one class
  would make every other class AlwaysAsk); (c) rows apply "from vault down to thread" and Setting has no thread place; (d) the
  Owner's loosening row at one project is a loosening below the vault, which a meet cannot express; (e) how a row composes depends
  on who wrote it (an Owner's explicit row, a policy holder, oneself, a parent), and a Setting's value does not carry that.
  Keys with one number each (the waits, the threshold) are Settings (`setting_keys()`).
- **checkin-2, mode rows are plain rows.** In a rooted vault a row that changes who must ask is authority and should be a signed
  act, like a signed Setting slot (ARCH-0086 1.6). Built: plain rows; `ACT_KINDS` is not declared.
- **checkin-3, rows the table lacks.** Table 1.15 has no row for an answer that does not settle yet (a quorum's vote; a go inside
  its window), for the cutoff or a replace of a held ask (choice 10 keeps held asks answerable, so the same must hold for the
  cutoff), for a withdraw of a go by window or by silence ("a go that is neither bound nor spent" covers them, the rows name only
  "answered"), or for the Gate's bind and spend of a go (1.17 and 1.8 have them for the act and the pass, not for the ask). Added as
  15 rows after the table's own.
- **checkin-4, project seats on the ladder.** The page's ladder is grantor, holders up the chain, Owner. Step 2 4.3 says Check-in
  reads "Project (lead, board)" and the brief says "lead, then board". Built as two rungs after the grantor (and the payer), before
  the holders. Where they belong is not written anywhere.
- **checkin-5, the payer is an untyped id.** Step 3 1.15: for an ask about money "whoever pays, read from the line".
  `HoldSummary.payer` is a plain `Id`: a person, an org or another vault cannot be told apart. Read as a person of this vault.
- **checkin-6, "backup-only, 90 days" counts as undoable.** The page does not say whether a delete with a 90-day backup may go
  ahead on silence. Built: yes.
- **checkin-7 (F30), an agent Owner widening a world asks too.** By default the affected people are asked whoever the agent is.
  The Owner can switch the guard off, as for the other eight (see `t10-widening`).
- **checkin-8, "the next holders up the grant chain".** Built as every person who holds the power at the act's place
  (`holders_of_power`); a chain of givers names who gave, not who holds now, and Grant keeps no "up" from the asker.
- **checkin-9, stop asking.** Step 3: "approve and stop asking (also a give, 1.8)". A Grant gives powers, not modes. Built: the
  settlement writes a rung-0 row (`Author::StopAsking`, NeverAsk, for the asker, the class, the place). Never on a guarded act.
- **checkin-10, the model's threshold.** "Each act class has its own threshold ... stricter for one-way acts, and the Owner may set
  it"; no number is given and the calibrator is "planned". Built: one key `checkin.sure_at_permille`, default 950.
- **checkin-11, a loosened erase with two Owners.** Built: under an Owner's loosening row to NeverAsk the act waits out the veto
  window only (the Owners may object); in any other mode it asks the ladder and waits out the window; a go before the window ends
  is kept until it ends. The page does not say which.
- **checkin-12, the quorum.** The act table marks Q "yes" or "optional", with no number and no rule for when a quorum is wanted.
  Built: `ProofWanted.quorum` counted against the live holders handed in at the answer; `decide` never sets it.
- **checkin-13, "used once" is kept twice.** CK-5 puts the spend on the ask; OP-1 puts "approve once" on Grant's pass, which
  the Gate makes from the answer. Built: the ask's `Bound`/`Spent` states so the Gate can spend in one commit with an expectation.
  The Gate must spend one of the two, not both; if the pass carries it, the ask's two states are redundant.
- **checkin-14, bound to the effect needs the Pack contract.** See trial point 1.
- **checkin-15, a deciding machine gone for good.** The ask stays on its machine (CK-11), so it goes with that machine. "The act
  is called again and asks again" is the Gate's; nothing here tells the asked people that the ask is gone.
- **checkin-16, the ladder needs facts the values do not carry.** See trial point 3.
- **checkin-17, the wait of an agent rung.** "No wait is ruled for an agent rung" (R2). Built: every rung waits the person rung's
  wait.
- **checkin-18, a rung's due row.** The Gate finishes a fired due row after the call, so the next rung's wait cannot reuse its
  key; each rung has its own due row, whose subject (one `Id`) cannot hold both the ask and the rung. `ask_of_due` finds the ask
  by a scan of the asks.
- **Smaller.** A Deny settles at once, also inside a window. An answer while an objection holds is refused. The Owner's "own proof"
  on a guarded act and H's "step-up for Admin" are the Gate's (a proof's strength at the call). An unknown class and a role with no
  cell read AlwaysAsk (but for a person's own ordinary reversible work: "no-role-reversible", above).

## Trial points

1. **Bound to the effect, without the Pack contract.** The core can declare the names of the nine effects (here, under
   `checkin.effect.*`, versioned) and make every row match by effect, so two verbs that declare the same effect meet the same row
   and no class name escapes it (tested). What it cannot do from below Pack is say which effects a verb reaches: the ask comes
   before the body runs, so the effect must be declared, and only the verb's declaration (Pack's) can declare it. "A pack cannot
   declare itself out" then holds only if (a) Pack refuses a verb that writes a core kind of a guarded effect without declaring it,
   and (b) the Gate, at the commit, compares what the batch reached with what was declared (`undeclared_guarded`). (b) is possible
   only for effects inside the Store on kinds the core owns (an erase of Memory rows, a change of keys). For the two that arrive
   with a pack (signing, a protected ref) and for every effect that leaves the Store, the core sees nothing and must trust the
   declaration.
2. **Modes as Settings.** The strictest of two modes can be defined in Setting: an `Int` with `LargerIsStricter` meets at the
   page's strictest (tested for all nine pairs). What breaks is the shape, not the order: checkin-1, points (a) to (e).
3. **What the ladder needs that the handed values do not carry.** `Seats` has the lead and board as ids; `SpawnParent.parent` and
   `HoldSummary.payer` are plain `Id`s; `core_grant::owners` gives ids. "A holder may answer only what it could do itself without
   asking" needs, for each of them, their kind (People), their role and whether they hold the power (Grant), and the mode rows
   applied to them: built as a `Candidate` per person that the Gate fills, looked up again at the answer (`AnswererNow`). Who is
   "behind a companion" or "the binder of an org's companion" is People's (`PeoplePart::companion_of`), and the Gate hands it.
   Also missing: whether the payer is a person of this vault (checkin-5); the room's owners for an add to a closed room
   (`#closed-room`); and "the next holders up the grant chain" as an order (checkin-8).
4. **CK-11 when the asked person answers on another machine.** It holds in data: the ask's kind stays on one machine, every move
   refuses on another (`checkin.wrong_machine`), and an answer given elsewhere is a travelling row (`checkin.answer_given`) that
   the deciding machine judges again, live, and deletes in the same batch (tested). What it costs: (a) the person on the other
   machine cannot see the ask except through the notifier, since the ask does not travel (`open_asks` lists only this machine's);
   (b) an answer given elsewhere is late by one exchange, and the deciding machine may by then have climbed or let go, so the
   answer is refused there and the person learns it only by a notice; (c) if the deciding machine is gone for good, its asks go
   with it (checkin-15); (d) Replica must carry `checkin.answer_given` rows only to the deciding machine, which the row names
   only inside its body (the ask id), not in a field Replica reads.

## Open questions and choices marked

- OPEN[D2-01] (`lib.rs`): the word "check-in" may get another meaning for recurring tasks.
- OPEN[C-07] (`mode.rs`): a row at the whole vault is `Reach::Vault`.
- CHOICE[C16] (`act.rs`), CHOICE[C17] (`decide.rs`), CHOICE[C28] (`ask.rs`, `spend`), CHOICE[C29] (`bind`), CHOICE[C34]
  (`withdraw`), CHOICE[C53] (`decides_here`), CHOICE[C54] (`on_due`).

## Invariants not tested here

- CK-5, its half "with the effect it allows": that the Gate joins `spend` to the effect's batch in one commit is the Gate's.
  Tested here: the spend's batch expects the ask as read, two spends from one moment leave one stale, a spend for another act or
  effect is refused.
- CK-6 and CK-11 between two real machines: Replica carries the rows. Tested here as two stores: a copied settled row is never
  spent on the other machine, and an answer passed on as data lands on the deciding one.
- CK-8 in full: that the run is not ended is Run's. Tested here: a hold writes nothing that drops the act or ends the run, and a
  held ask stays answerable.
- CK-12's "the pass of that go is ended (1.8)": Grant's and the Gate's, from the `checkin.settled` marker.

## Lifted

No code was lifted and no engine file was read. Followed from the lift map's description of `crates/oneiron/src/check_in/`
(section 10): the order of the three modes, "skip unavailable rungs with a receipt", "capture each wait on entry and recheck the
live answerer", "`until` ends the ask before a simultaneous delay-window expiry", and binding the pending ask to the effect digest
with the spend in the consuming act's transaction.

## For the lead

- The Gate must: judge the power first and hand the verdict in; read `read_mode_rows` and the defaults and call `mode_in_force`,
  `standing_row`, then put `port::sureness_question` to the model port and call `decide`; for an ask, build the `LadderValues`
  (a `Candidate` for every person named: kind, role, power) and call `ladder` then `open` in the commit that keeps the held act;
  at `tick`, map each fired due row with `ask_of_due` and call `on_due` between Schedule's `start` and `finish`; drain
  `checkin.settled` (resume on a go, drop otherwise) and `checkin.notice` (hand `notice` to the notifier); at the answer, look up
  `AnswererNow` live; spend with `spend` (inside the Store) or `bind` then `spend` (outside), joined to the effect's commit; carry
  `checkin.answer_given` rows to the deciding machine; check `undeclared_guarded` at the commit; write the receipts.
- Pack must let a verb declare the effects it reaches by name (trial point 1) and the class of its act (an `ActClassDecl` for a
  pack's own class).
- Grant: "approve once" on a pass and the spend on the ask are two carriers of one rule (checkin-13): one must go.
- Schedule: a `DueKey` subject of more than one id would remove the scan of `ask_of_due` (checkin-18).
- Line: `HoldSummary.payer` should say what kind of payer it is (checkin-5).
- Outside crates added: none.

## Left to build

The room's owners as a rung for an add to a closed room (`#closed-room`); the calibrator of sureness and its weekly report
(`#check-in-sureness`, planned on the page); the earned loosening offered after a streak (the ramp) and the Owner's tap that writes
the row; "change the ladder or the waits: the ladder must still end at someone who holds the power"; a threshold per act class;
notices that escalate by channel (the notifier's); signed mode rows in a rooted vault (checkin-2).

## Size

- First pass: code 2,488 lines, tests 939 lines, 33 tests. Second pass: see the last part of "Second pass".

# Second pass

Builder: Claude Opus 5.5, wave 6, Sun 29 Nov 2026. Copy: `build/w6/checkin-2/core`. Changed only `crates/checkin/`. Read:
the Gate's NOTES-WALK, NOTES-J2, NOTES-G6-CALL (g6-3, g6-12), NOTES-G7-EFFECT (g7-18, g7-19), NOTES-G3 (g3-24 and its list),
NOTES-VERBS-A (verbs-a-15); DESIGN.md 3.7 and part 5; step 3, 1.14, 1.15 and 1.17; ARCH-0082 (`#role-defaults-title`,
`#catastrophe-floor`, `#owner-own-acts`, `#bypass-grant-row`, `#no-answer-title`, `#ai-owner`, `#human-owner-deputy`); DEC-0006
`#ladder-grants` and `#undo-class`; ARCH-0043's erase row. The Gate's code was read to keep its build: it builds `AskRow`,
`AskPlan`, `Act`, `Asker`, `Rung`, `Ladder`, `DecideIn`, `LadderValues`, `Settlement` by literal (no field added to any), matches
`Decision` and `AskState` (no variant added), and matches no `AskTo`, `RungKind`, `SettledBy`, `GoBasis` or `WithdrawReason`.

## What was added, and for whom

| Item | For | Added |
|---|---|---|
| 1 | walk 5.11 | `AskTo::OwnProof(PersonId)` (a variant of an enum the Gate builds and never matches); `own_proofs(kind)`; `decide` holds an Owner's erase for his own confirm; `ladder` gives that ask its rungs (the actor, no wait; the other Owners, told, who may object); `answer` takes the confirm from the actor alone on that kind; `notice` and `open_asks` name the other Owners at once (`may_object`) |
| 2 | J2 trial point 1, tick-4 | `owed_markers(ask)`: the (work, key) of `checkin.settled` and `checkin.notice`, for the Gate to clear in the act's own commit. `answer_and_bind`: NOT built (checkin-21, below) |
| 3 | g7-18, g7-19 | `silence.rs`: `end_of_silence(&AskRow) -> SilenceEnd { kind, climbs, at_top, end }`, `kind_of`, `AskKind`, `AtTop`, `End`, `WhyNoEnd::by_rule`. `open` and `on_due` follow it (a climb only where `climbs > 0`, hold or go ahead as `at_top` says, let go at `End::LetGoAt`) |
| 4 | g6-3 | `SettledGo` and `settled_go(&AskRow)`: the basis of a resumed act, beside `GoBasis` (which keeps its variants) |
| 4 | g6-12 | `GateWithdrawReason::HeldActDropped`, `withdraw_by_gate`, the word `checkin.withdrawn.held_act_dropped` |
| 4 | checkin-12 | Setting key `checkin.quorum_holders` (default 0: no quorum; unreadable: never met, so it holds) and `quorum_of(&Value)` for `ProofWanted.quorum` |
| 4 | checkin-17 | Setting key `checkin.agent_rung_wait_ms` (default 24 h, the person rung's), `RungWaits`, `ladder_with_waits`; `ladder` is it with one wait for both |
| 5 | j2-1 | `jobs()`: the three jobs declared "may be taken again"; the due rows are armed under the same declaration |
| 6 | verbs-a-15 | `setting_change_reaches(key, Direction, security_controls) -> BTreeSet<Name>`: `{checkin.effect.security_control_off}` when the key is a security control and the change is loose (`Direction::is_loose`: a loosening or "cannot tell"), else empty |

## What behaviour changed

1. **An Owner's erase is no longer a go. It is held for his own confirm by hand** (H; K for an agent Owner) over the exact
   effect, and with two or more Owners it also waits out the veto window, inside which the other Owners may object. With one
   Owner the erase used to go at once (`Go(OwnersOwnProof)`); now `decide` answers `Ask` with `to: AskTo::OwnProof(owner)`. The
   page's sentences: ARCH-0082 `#role-defaults-title`, Erase (C), Owner: "own, plus veto window", where "**own** means it acts on its
   own proof"; ARCH-0082 `#ai-owner`: "K replaces H." and "On C rows, K is the 'one confirm by hand'"; DEC-0006 `#ladder-grants`:
   "An Owner erases with one confirm on its own proof: H, or K when the Owner is an agent"; DEC-0006 `#undo-class`: "A one-way verb
   always goes through the owner-checked preview and confirm. ... No surface reaches a one-way verb with a write token alone." The
   first pass read "own proof" as the call's own proof. That was a fault in Check-in's rows, and it is mended for erase. A
   person's statutory request still skips the window, not the confirm. No row of his loosens his own confirm ("No standing grant,
   bypass grant or approve once covers it", DEC-0006); his row that loosened erase for one project opens it for a Deputy as before.
2. Check-in's three jobs declare "may be taken again" (item 5).
3. Nothing else: `withdraw`, `ladder`, `on_due`, `open` behave as before for every ask the first pass could open (all 33 old
   tests pass; one changed its Owner half, which moved to the new tests).

### The three sentences on an Owner's erase, and what the page says

- DESIGN.md 5, first row: "The guarded acts ask, for every role but Owner." (ARCH-0082 `#catastrophe-floor`: "A C row is
  AlwaysAsk for every role but Owner").
- DESIGN.md 5: "Erase asks: (2) data with no copy; (1) 'Erase is irreversible, so always ask makes sense' [his, 10 Nov 2026]".
- DESIGN.md 3.7: "two acts of the Owner skip the ask, turning off his own guard and his own export" (ARCH-0082 `#owner-own-acts`:
  "Two of the Owner's own acts skip the catastrophe ask ... The ask stays for everyone else and for agents").
- They pull against each other only if "ask" means the ladder. The page's answer: the Owner is at the end of the ladder ("The
  chain ends here"), so nobody above him is asked ("for every role but Owner"); but his C acts are not free: two of them "skip the
  catastrophe ask", so the others take it, and for the Owner that ask is his one confirm on his own proof (`#ai-owner`, DEC-0006).
  Read so, all three hold: an Owner's erase asks HIM, once, by hand, plus the window with two or more Owners. The finding is
  Check-in's (mended), and one is the design's: CK-2 (checkin-19).

## The kinds of ask, who is asked, what ends each on silence

| Kind (`AskKind`) | Opened for | Who is asked | What ends it when nobody answers |
|---|---|---|---|
| `Ladder` | a write the mode makes ask; a guarded act of anyone but an Owner | grantor, payer, lead, board, holders, Owners (each one who could do it without asking) | climbs one rung at each rung's wait (24 h); at the top it HOLDS with a card (AlwaysAsk, or an act that cannot be undone): nothing ends the hold (checkin-22); the asker's cutoff lets it go |
| `Ladder`, AskWhenUnsure, undoable act | as above | as above | climbs, then GOES AHEAD with a receipt and its undo (settled by silence) |
| `LadderAndWindow` | a guarded erase or vault delete by a non-Owner with 2+ Owners | the ladder; the Owners may object | as `Ladder`: the window is no proof while an answer is wanted (a go that landed settles at the window's end) |
| `LadderWithoutWait` | the Gate's ask about an unknown send (GA-5) | the Owners, by hand | nothing: no wait runs out; BY RULE ("a person is asked, once"); the intent stays unknown and its hold held (g7-18, g7-19) |
| `WindowOnly` | erase or vault delete under an Owner's loosening row to NeverAsk, 2+ Owners | the other Owners, to object | the window's end is the proof (a go by delay); a live objection has no end (checkin-25) |
| `OwnData` | someone else's act on a person's own data, no standing yes | that person | nothing, BY RULE (CK-9); no cutoff is taken |
| `Affected` | an agent's widening of a world | the people it affects | nothing: no wait is ruled (checkin-23); the asker's cutoff lets it go |
| `Payer` | the payer of a line, when the act itself would go (`ask_the_payer`); on a ladder ask the payer's own rung comes first | the payer alone | nothing: no wait climbs past the payer; a no, a withdrawal or the asker's cutoff end it |
| `OwnProof` | an Owner's own erase | the Owner himself; the other Owners are told and may object in the window | nothing: "C rows wait as long as it takes" (checkin-24); his deny, a withdrawal or his cutoff end it |

The kinds with no end that are neither exception (own data; the ask about an unknown send) are marked: checkin-22 to checkin-25.

## How many commits one act that asks takes under step 3's tables

- The tables' own commits are **three**: 1.17 "prove and judge" ("for 'held', the held act ... and its ask (1.15) in one commit");
  1.15 "answer" ("one settlement ...; and a marker for the Gate"); 1.17 "apply the body's batch" ("One commit: the batch, the
  receipt, the spent answer if there was an ask, what a changed key's hook owes, the markers"). J2 counted six: the other three
  are the settled marker's clear (tick-4), the notice marker's clear, and the feed reader's acknowledgement (in no table).
  With `owed_markers` the two clears ride in the act's commit (tested: `an_act_that_asks_lands_in_three_commits_when_its_markers_
  clear_with_the_act`), so the Gate can reach four, and three if its feed acknowledgement rides with the act too.
- **Fewer than three is not allowed** (checkin-21). The short way runs the act in the `call` that carried the answer. 1.17's row
  "held | resume" says who and when: "the Gate, at `tick`, from the marker that the settlement of the ask committed"; step 2, 4.4
  puts the resume in `tick` too. So `answer_and_bind` is not built. What the tables would need:
  - in 1.17, a row "held | resume at the answer | the Gate, in the `call` of an answer that settles the ask with a go, on the
    machine that holds the held act (CK-11), for an effect that is a write in the Store | one commit: the settlement, the act's
    batch, two receipts (the answerer's call and the actor's act), the spent go | applied; or stale";
  - in 1.15's "answer" row, "a marker for the Gate" becomes "a marker for the Gate, or, when the Gate resumes in that call, the go
    spent in the same commit and no marker";
  - and three rules in words: a stale act loses no answer (the answer then lands alone, with its marker, as GA-6's second commit
    does for a refusal); the act's receipt names its own actor, not the answerer; an answer that does not settle (a quorum's
    vote, a go inside its window) and an effect that leaves the Store keep the marker way. GA-2 (judged again at that write),
    GA-4 and CK-5 (the spend expects the ask as read), CK-2 (the answerer is not the asker) and CK-11 hold unchanged. Then: two
    commits.

## Not built as designed (second pass), `rg 'TRIAL\[checkin-(19|2[0-9])\]'`

- **checkin-19, CK-2 and the Owner's own confirm.** CK-2: "Nobody settles their own ask: not the opener". The page makes the
  Owner the one who settles the hold of his own erase ("own: it acts on its own proof"; "one confirm on its own proof"). If that
  hold is an ask, the two contradict. Built: an ask of its own kind (`AskTo::OwnProof`) that only the actor settles, by his
  confirm (H, or K with a key's strength) over the exact effect; on every other kind `answer` keeps CK-2 as before (tested).
  The design must say that a confirm on one's own proof is not an answer to a proposal, or give the hold a row that is not an ask.
- **checkin-20, the one confirm on every C row.** `#ai-owner`'s "On C rows" and DEC-0006's "A one-way verb always goes through
  the owner-checked preview and confirm" cover every C row of the Owner, not only erase. Changed for erase only (the item's
  scope); vault delete, ownership transfer, keys, a security control, secrets in bulk, signing and the protected ref still go
  on his own proof. Applied to all, the Owner's `checkin.write_mode_row` would be held, because that verb declares
  `security_control_off` on every row it writes, even a tightening (the Gate's verbs-b; see checkin-28), and DEC-0006 adds that
  "Inside its scope, a live bypass grant replaces the one-way confirm for the other catastrophe classes" (not erase).
- **checkin-21, the short way.** Above: against 1.17's "resume" row; not built.
- **checkin-22, a held ladder ask never ends.** "It holds. A card explains the hold." The page rules the hold and nothing that
  ends it: with no cutoff the held act, its ask and the run that waits on it stay until someone fixed at opening answers.
- **checkin-23, an agent's widening has no wait.** The people it affects are asked with no wait ruled; nothing ends it on silence.
- **checkin-24, the Owner's own confirm has no wait.** "C rows wait as long as it takes"; his erase held for his confirm stays
  until he confirms, denies, or the act is withdrawn.
- **checkin-25, an objection that is never taken back.** "An objection holds it"; ended only by the objector, by his ceasing to
  be an Owner, or by the live Owners agreeing. Silence ends nothing.
- **checkin-26, the Gate's ask about an unknown send is known by its shape.** The Gate builds it by hand (a ladder rung of the
  Owners with no wait), and no field of the row says what asked; `kind_of` reads a ladder rung without a wait as that ask. A
  field "asked by the core, about an unknown outcome" would need a new field on `AskRow` (which the Gate builds by literal).
- **checkin-27, a withdrawal because the Gate dropped the act.** 1.15's withdraw row names three reasons (run cancelled, fork
  ended, pack switched off); "the held act was dropped" is not one, and 1.17's drop follows the ask's end rather than causing it.
- **checkin-28, which Setting keys are security controls.** No declaration says it: Setting's `KeyDecl` has no such field (nor a
  key class, pack-5), so the list is handed in. Until a declaration carries it, the list is empty and `setting.set` never meets
  the floor. Of Check-in's own keys, `checkin.veto_window_ms` is the one a loosening of which weakens a C row's proof (the D of
  erase and vault delete); it is not declared as one here, since no declaration can say it yet.
- **checkin-29, an AI Owner's own two acts.** `#owner-own-acts` ends "The ask stays for everyone else and for agents": this may
  mean an agent Owner's own guard-off and export ask. Built as before: any Owner's own two acts skip ("The table and the ladder
  do not change" for an AI Owner).
- **checkin-12 and checkin-17, extended**: the quorum's number and an agent rung's wait are Settings now, with the defaults above;
  the page still gives no number and no rule for either.

## The exact calls the Gate must make

1. Nothing new for item 1: `does_it_wait` calls `decide`, gets `Decision::Ask(plan)` with `plan.to == AskTo::OwnProof(owner)`
   for an Owner's erase, and `ladder(plan.to, &values, ...)` builds its rungs from `values.owners`; `open` as before. The Owner's
   confirm comes through `checkin.answer` (`core_checkin::answer`) on the held act's ask, ConfirmByHand over `ask.act.effect`.
   An agent Owner's confirm is K: `checkin.answer` hands `Strength::HostWord` (verbs-b-22), so it is refused until the proof's
   strength is handed in. A Gate `match` on `AskTo` (none today) needs one more arm.
2. In place of `ladder`: `ladder_with_waits(.., RungWaits { person_ms: <checkin.rung_wait_ms>, agent_ms: <checkin.agent_rung_wait_ms> })`.
3. Where a class wants a quorum: `plan.proof.quorum = quorum_of(&<checkin.quorum_holders in force>)` before `open`.
4. `resume_held`: write `settled_go(&ask)` in the resumed act's receipt (gate-g6-3); in the act's own commit, for each
   `(work, key)` of `owed_markers(ask_id)`, put the snapshot's marker with that work and key into `CommitPlan.clear` (tick-4).
   `drop_held` / `close_ask`: `withdraw_by_gate(view, ask, GateWithdrawReason::HeldActDropped, here)` (gate-g6-12).
5. `setting.set`: before `decide`, `act.reaches.extend(setting_change_reaches(&key, core_setting::direction(decl.rule, &from, &to), &security_controls))`,
   the list from the keys' declarations once one carries it.
6. Jobs: the `taken_again` overlay for Check-in's three jobs in `tick/due.rs` changes nothing now.

## For the lead (second pass)

- `crates/gate/src/tick/joined.rs`: `a_crash_after_the_claim_of_a_rungs_wait_loses_the_wait_when_the_job_is_not_taken_again`
  showed the first pass's declaration; with `jobs()` now "may be taken again" its ask climbs, and its last assertion fails at
  the merge. Remove it, or turn it into "the declaration carries it".
- `crates/gate/src/walk/item_05_memory.rs`: 5.11 `item_5_an_erase_waits_for_an_ask` expects `held`, which the Gate's unchanged
  path should now give (not run here: cargo runs only for `core-checkin`): lift its `#[ignore]` and run it. 5.12,
  5.13 and `tick/joined.rs`'s erase test call `memory.erase` as the Owner and expect `done`: once the writer check (gate-g7r-15)
  lets them run, each must answer the Owner's confirm and tick first.
- Setting: a field on `KeyDecl` that says a key is a security control (checkin-28). Gate (verbs-b): `checkin.write_mode_row`
  should reach `security_control_off` only for a loosening, by the same function (checkin-20).
- The step 3 tables: the row for the short way (checkin-21), the withdraw reason (checkin-27), and the ends on silence
  (checkin-22 to checkin-25). DEC-0006 / step 3: CK-2 and a confirm on one's own proof (checkin-19).
- Outside crates added: none.

## Invariants not tested here (second pass)

- The Owner's confirm through `Gate::call` and `checkin.answer`, and its resume at `tick`: the Gate's (tested here at the move).
- The clears of `owed_markers` in the Gate's `CommitPlan.clear`: tested here as a `Change` built by hand with `Op::Clear`.

## Size (second pass)

- Code: 2,840 lines (`src/*.rs` without the two test files; `silence.rs` 163 new). Tests: 1,363 lines (`src/tests.rs` 938,
  `src/tests_second_pass.rs` 425 new): **47 tests, all pass** (33 of the first pass, 14 new), no warning.
- Last `nice -n 10 cargo check -p core-checkin --tests` after a touch: 15.7 s; last `nice -n 10 cargo test -p core-checkin`
  after a touch: 6.6 s, the 47 tests in 0.01 s.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. The original breaks were checked on 2026-12-23; the last three were added on 2026-12-28.

- **secret leaves**: An Owner's own export of another person's data still waits for that person's own answer. Guard: `tests::owner_export::the_owners_export_of_another_persons_data_is_not_his_own_export`. Break: in `src/decide.rs`, `decide_with_guards`, `if let Some(own) = act.own_data {` becomes `if let Some(own) = act.owner_own.filter(|own| actor.is_owner && owner_own_skips(*own, &guarded)) { return Decision::Go(GoBasis::OwnerOwnAct(own)); } if let Some(own) = act.own_data {`.
- **read/write beyond grant**: A risky Setting change that cannot be compared reaches the security-control-off guarded effect. Guard: `tests::second_pass::a_risky_setting_change_that_cannot_be_compared_reaches_the_guarded_effect`. Break: in `src/act.rs`, `setting_change_reaches`, `if direction.is_loose() && mark == SetBy::Risky {` becomes `if direction == core_setting::Direction::Loosens && mark == SetBy::Risky {`.
- **read/write beyond grant**: A device hand-over held by a co-owner's objection cannot settle until the objection ends. Guard: `ask::handover_settle_tests::a_hand_over_held_by_a_co_owners_objection_cannot_settle`. Break: in `src/ask.rs`, `check_handover_waiting`, `if ask.state == AskState::HeldByObjection || !ask.objections.is_empty() {` becomes `if false && (ask.state == AskState::HeldByObjection || !ask.objections.is_empty()) {`.
- **read/write beyond grant**: A device hand-over is settled only on the target Owner's holder key of key strength. Guard: `tests/gate_tail_a/main.rs::owner_does_handover::owner_does_handover` (in `core-gate-tests`). Break: in `src/ask.rs`, `check_handover_proof`, `let key_ok = accepted.contains(&given.proof) && given.proof == ProofKind::HolderKey && given.strength >= Strength::Key;` becomes `let key_ok = accepted.contains(&given.proof) || true;`.
- **read/write beyond grant**: A go is spent at most once, by the Gate, with the effect it allows. Guard: `tests::room_add_cases::an_add_that_was_not_asked_about_spends_no_ask`. Break: in `src/ask.rs`, `spendable`, `if effect != ask.act.effect {` becomes `if false && effect != ask.act.effect {`.
- **read/write beyond grant**: an ask that was withdrawn, replaced or let go allows nothing afterwards, also when a go had landed and was not yet bound or spent. Guard: `tests::ck_12_a_withdrawn_ask_allows_nothing`. Break: in `src/ask.rs`, `withdraw_with`, `ask.state = ASK_LIFE.go(ask.state, AskMove::Withdraw, AskState::Withdrawn)?;` becomes `let _ = &ask.state;`.
- **read/write beyond grant**: an ask that was withdrawn, replaced or let go allows nothing afterwards, also when a go had landed and was not yet bound or spent. Guard: `tests::a_new_ask_for_the_same_slot_replaces_the_old`. Break: in `src/ask.rs`, `file_ask`, `old.state = ASK_LIFE.go(old.state, AskMove::Replace, AskState::Replaced)?;` becomes `let _ = &old.state;`.
- **read/write beyond grant**: A stop-asking standing row never lets a guarded act go without an ask. Guard: `tests::a_standing_row_never_covers_a_guarded_act`. Break: in `src/mode.rs`, `standing_row`, `if !act.guarded(actor.kind).is_empty() {` becomes `if false {`.
- **read/write beyond grant**: An Owner's mode row that loosens a guarded effect beyond how it stood reaches the security-control-off guard. Guard: `tests::row_change::an_owners_row_reaches_the_guard_only_when_it_is_looser_than_it_stood`. Break: in `src/mode.rs`, `row_change_reaches`, `if owners_row_of_a_guard && row.mode < stood_at {` becomes `if owners_row_of_a_guard && row.mode < stood_at && stood_at == Mode::AlwaysAsk {`.
- **read/write beyond grant**: A sudo mode lapses exactly idle_ms after its last use, and a length of zero keeps no mode in force. Guard: `tests::sudo_mode::a_sudo_mode_is_not_in_force_at_its_length_or_with_a_length_of_zero`. Break: in `src/sudo.rs`, `sudo_in_force`, `row.filter(|row| row.last_use <= now && now.0 - row.last_use.0 < idle_ms)` becomes `row.filter(|row| row.last_use <= now && now.0 - row.last_use.0 <= idle_ms)`.
- **cash leaves**: A payer on a later rung settles with one yes only when the payer could do the act itself live. Guard: `tests::payer::a_payer_on_a_later_rung_settles_with_one_yes_only_when_it_could_do_the_act_itself`. Break: in `src/ask.rs`, `payers_rung_go_settles`, `on_a_later_rung && may_answer && proof.quorum.is_none() && proof.window_ms.is_none()` becomes `on_a_later_rung && proof.quorum.is_none() && proof.window_ms.is_none()`.
- **sole-copy data lost**: Switching an Owner's erase guard off never skips the veto window of the other Owners. Guard: `tests::second_pass::a_guard_switched_off_never_skips_the_veto_window_for_an_erase`. Break: in `src/decide.rs`, `decide_with_guards`, the line `if let Some(ms) = window { return window_only(ms, Mode::AlwaysAsk, Vec::new()); }` is deleted.
- **sole-copy data lost**: An ask has a stable row key and changing either the held act or its effect gives another row. Guard: `tests::an_ask_row_depends_on_both_the_held_act_and_the_effect`. Break: in `src/ask.rs`, `ask_id`, `AskId::of(&[&act.held_act.to_stored(), &act.effect.to_stored()])` becomes `AskId::of(&[&act.held_act.to_stored()])`.
- **owner locked out**: The count of climbs left starts at the current rung, stops at the first rung with no wait and never counts a climb past the top. Guard: `tests::silence_counts_only_the_remaining_climbs_up_to_the_first_rung_without_a_wait`. Break: in `src/silence.rs`, `end_of_silence`, `climbs += 1;` becomes `climbs += 2;`.
- **sole-copy data lost**: Every erase entry survives a tie in time; the older entries come first, ties in key order. Guard: `tests::activity_entries::erase_entries_at_one_moment_are_ordered_by_key_after_earlier_entries`. Break: in `src/activity.rs`, `read_erase_entries`, `(a.0, &a.1).cmp(&(b.0, &b.1))` becomes `(a.0, &b.1).cmp(&(b.0, &a.1))`.

## Trial points audited for Wave 0 strict marks gate

- **TRIAL[checkin-30]** `core/core-checkin/src/mode.rs:182`: no page says what becomes of a mode row whose author is erased; built so the decision stays under a stand-in author, including an erased Owner's loosening (any Owner clears it).

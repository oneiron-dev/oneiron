# pack-linear: notes of the first build and of its six mend runs

- Lines of Rust (tests apart): 2,443 (`src/` without `tests.rs`), of which 279 were the forms of `tasks` spelled again;
  since then `tasks_forms.rs` names the types of `forms-tasks`, the crate `tasks` publishes them in, and spells none.
  Tests: 1,063 lines (`src/tests.rs`, `tests/linear/`). The old code it stands for: 6,803 lines
  (11,919, less 3,456 dropped and 1,660 of tests). The second mend run added 175 lines of code net (the account id,
  the push's input and its comparison, the settlement with unmapped fields, the owed push's work, the released key's
  refusal, the push act's row, the receipt words) and 355 lines of tests (the push through the base host against a stand-in of Linear).
  The third added 130 lines of code net (the sent fields' hashes in the push's input and their comparison, the owed
  mark without an ask for a linked issue, the count of told changes as the work's key, the sweep's checkpoint and
  the query's `updatedAt` filter, the entry that hears the kinds of `tasks`) and 106 lines of tests; the owed push's
  entries moved to `src/body/owed.rs` (body.rs 744 lines).
- The fifth mend run (after tasks' tracker moves landed: the tracker's body may only revise a task's LINE with
  `ReviseArgs.expected` and read): the inbound title revises the line alone at the edit number `tasks` told last
  (`TrackerChanged.edits`, kept as `LinkRow.told_edits`); the description, priority, assignee and status are MIRROR
  fields of the link's row (Linear's hash in `remote`; since the sixth mend run, a change made only in Linear updates
  the link's mirror and is no clash) and move no task: no
  `tasks.assign`, `tasks.reassign` or `tasks.cancel` from an inbound change, and the Grant asks `tasks.get` and
  `tasks.revise` alone. `TrackerChanged` carries `place` and `edits`, `ReviseArgs` `expected`, each at the end (both
  are types of `forms-tasks`; their bytes are kept there, in `kept_bytes.tsv`). Code: 48 lines added, 84 taken out.
- The sixth mend run (on the second reading of the fifth): the push test asserts the broker's receipt of the login's
  use (`CustodyReceipt::Used` on the act's intent row: host `api.linear.app`, class `Send`), so sentence 1 is PASSED;
  a bind, an unbind and a mapping edit keep the counts `tasks` told (`LinkRow::told_counts`: `changes_told` and
  `told_edits`), and the pack's own revise takes the edit number `tasks` answers (`Revised.edits`); a change made only
  in Linear to the description, the assignee, the status or the priority updates the link's MIRROR (`LinkRow.mirror`:
  the vault's hash it stood on) and is applied, no clash, as old `task_verb/linear_store.rs` 131 to 145 and 219 to
  222 applied it to its mirror fields; a clash is only where both sides moved the field since the base. The vault's
  side of a field it does not read (the priority, which `tasks` keeps none of) is the base it last agreed on
  (`merge::vault_side`), so Linear's 0 after a create is no move of the vault's. Code: 72 lines net (111 added, 39
  taken out); tests: 121 lines added.
- `cargo check -p pack-linear` after a one-line edit: 1.9 s on the builders' machine (load 30); the pack's tests
  3.7 s warm with cargo's own start (load 30); `tools/test_change.py`: 43 tests, run 4.8 s (load 59).
- One outside crate beside mail's: `chrono` `=0.4.45`, no default feature, `alloc` (the old wire read `updatedAt` with
  `DateTime::parse_from_rfc3339`); it is already in the lock file for mail, so its first build cost nothing here. The
  boundary lint names it as a clock crate (soft): no clock feature is on.

## The gate (the brief, section 6)

sentence | state | test, or the need
---|---|---
1. A task bound to a new issue: one push creates the issue through one request of class `send`; the receipt names the host; the link holds both watermarks and the field hashes | PASSED | `send::an_approved_push_leaves_once_with_the_kept_login_and_settles_the_link_with_its_default_state_unmapped`: a login the Owner kept with the core's verb, bound to the pack's account id, and a stand-in of Linear's `POST /graphql` at Linear's own host (`Build::reaching`); ONE create counted at the stand-in, the kept login placed bare in `Authorization` by the broker, the link settled on the issue id the create asked for, the team's default state kept apart as unmapped; nothing leaves again at later ticks or after a close and a reopen. The stored link holds both watermarks (the task's revision 1, the issue's `updatedAt`), the hashes of the four fields Linear holds a mapped value of, and no pending act; the push's receipt ends in `linear.pushed`; the outside effect's receipt (the broker's `CustodyReceipt::Used` of the kept login, on the act's intent row) names the host `api.linear.app` and the class `Send`, once (seen red with `Write` expected).
2. The pull applies a change through the verbs of `tasks`; our own push coming back is a no-op; a clash overwrites neither | NOT PASSED | G27 (the pull's query cannot leave as a read: through the base host the pull is refused `gate.read_outside_not_a_read`). Built: the title through `tasks.revise` of the line at the told edit number (`ReviseArgs.expected`); the edit number `tasks` answers is the next one named, and a bind, an unbind and a mapping edit keep the number told (`send::an_unbind_a_rebind_and_a_push_keep_the_edit_number_tasks_told`, `merge_rules::a_link_made_again_keeps_the_counts_tasks_told`, `merge_rules::the_edit_number_tasks_answers_to_the_packs_own_revise_is_kept`); a refusal (`tasks.moved_since_read`) keeps Linear's title as a clash, tried no more; every other field is a mirror field of the link's row and moves no task: a change made only in Linear updates the mirror, no clash (`merge_rules::a_description_changed_only_in_linear_updates_the_mirror_and_is_no_clash`, `..an_assignee_..`, `..a_status_..`, `..a_priority_set_only_in_linear_is_no_clash_while_tasks_gives_none`), a clash only where both sides moved the field. The forms: `with_tasks::the_forms_of_tasks_this_pack_spells_are_the_real_packs_byte_for_byte`; no move in the Grant: `tests::no_verb_spends_deletes_a_task_or_touches_a_grant`. The merge's rules pass as pure tests (`merge_rules::*`).
3. After a close, a reopen and a tick the pull runs once from the stored cursor; a replay writes no second event and sends nothing twice | PART | The push half: nothing is sent twice after a close and a reopen (`send::an_approved_push_...`, `send::an_owed_push_is_the_packs_own_work_that_asks_and_leaves_once_after_the_yes`). The pull half NOT PASSED: G27; an unknown outcome is never looked up (LOOKUP-BODY). Pure: `a_replay_changes_nothing`, `a_create_already_journalled_is_not_sent_twice`.
4. A delivery whose signature fails writes nothing; one for an unlinked issue is `ignored` and creates, deletes and relinks nothing | NOT PASSED | G5, G27. A change handed in by any caller is refused: `gate::a_change_handed_in_by_a_caller_is_refused_the_pull_alone_applies` (a typed caller's refusal only).
5. A Member who cannot read the task reads neither its link, nor its events, nor its provenance | PASSED | `with_tasks::a_member_who_cannot_read_the_task_reads_neither_its_link_nor_its_provenance`: real events (a mapping edit by the task's owner) that the Owner reads; the Member is refused the hidden task's link and provenance (`linear.no_such_task`) and reads his own task's link and event as the control; out of his place each verb, with its own form (`TaskRef`, `ProvenanceArgs`), gets the core's `grant.missing_power`.
6. Erasing the task removes its link and its events; no field value stays in a row of this pack | PASSED | `with_tasks::before_the_erase_the_link_and_its_issue_row_are_stored` (link, issue row and an event stored) and `with_tasks::erasing_the_task_removes_its_link_and_its_issue_row` (the pack switched off by the core's verb, the Owner's erase through the core, then the scan of every stored row: none of the pack's); and after a real push and its settlement (`send::an_approved_push_...`), the erase leaves no link, issue, event or push row, and no stored row holds the task's words (which were stored before the erase and sent).
7. The losses: a planted secret meets the core's scan before the push leaves and the key reaches no row, body or receipt; no verb spends, deletes a task or touches a Grant | PART | first half PASSED: `send::a_task_holding_the_kept_login_is_stopped_by_the_cores_scan_and_the_login_reaches_no_row_of_the_pack` (a task whose line holds the kept login's value: the push is refused `gate.request_carries_a_login` before anything is journalled, the stand-in takes nothing, and only the task's own row holds the value: no row of the pack or the Gate). Second half: `tests::no_verb_spends_deletes_a_task_or_touches_a_grant` reads the declaration only (no `tasks.finish`, the push's declared loss); no run-time check of Grants and charges.

Ruling 6 of the first mend run ("owed is written on a real task edit"): PASSED, `send::a_real_task_edit_after_a_settled_push_marks_the_push_owed_at_the_tasks_place` (the real `tasks` with `tasks.tracker.filler` naming this pack fills the entry at the task's place).

What every pack owes: installed with no step by hand (`every_pack::linear_is_installed_and_its_pull_runs_with_no_step_by_hand_and_does_nothing_with_no_team`);
close, reopen, tick (`every_pack::after_a_close_a_reopen_and_a_tick_the_pull_runs_again_with_the_same_result`; the push's
close and reopen in `send::*`); a second reader (`every_pack::a_person_with_no_role_is_refused_and_a_member_holds_only_the_reads`,
`with_tasks::a_member_who_cannot_read_...`); the erase with the body switched off (`with_tasks::erasing_...`). No Grant is given by hand
in any test: the pack asks the core's read power and its own verbs at install.

## The old lines each piece stands for

piece | old files (lines) | new
---|---|---
PORT the merge both ways | `linear_sync/engine.rs`, `model.rs`, `codec.rs` (1,439) | `merge.rs` 231, the row forms of `forms.rs`
PORT the webhook's half and the event rows | `linear_sync/webhook.rs`, `mirror_event.rs` (756) | `Mapping::read_delivery` in `wire.rs`, `apply` in `body.rs`, `EventRow`
REWRITE the declaration, kinds and doors | `linear_sync/mod.rs`, `tables.rs`, `facade.rs`, `facade_types.rs`, `storage_codec.rs`, `task_verb/linear_store.rs`, `store/linear_*`, `api/facade/linear_doors.rs`, the verb-wire and records folders (1,894) | `lib.rs`, `declaration.rs`, `forms.rs`, the link verbs of `body.rs`
REWRITE the pull job and the push | `oneiron-server/src/linear_host.rs` and its folder, `api/linear_push.rs`, `config/linear.rs` (1,890) | `push`, `push_outcome`, `pull` of `body.rs`, the six keys
REWRITE the requests to Linear | `oneiron-linear/src/source.rs`, `egress.rs`, `webhook.rs`, `lib.rs` (633) | `wire.rs` 250
REWRITE the owner's title edit, as cases | `task_verb/mirror_edit.rs` (191) | `edit_mapping` of `body.rs`

Where each shape is read from (for the tests that will run against a stand-in): the page query (`last`/`before`,
`orderBy: updatedAt`, the team's filter with `updatedAt: { gte }` added for the checkpoint, the nodes reversed to oldest first, `hasPreviousPage` and `startCursor`), the issue fields and
the page's `pageInfo` from old `oneiron-linear/src/source.rs` lines 18 and 205 to 237, exactly (SCHEMA under NOT
DONE); `Issue.priority` is read as a whole `Float`; the create mutation, `IssueCreateInput.id`, `teamId` and `IssuePayload.success`/`issue` from
`egress.rs`, as the stand-in of `tests/linear/send.rs` answers them (the team's default state, no assignee, priority 0);
a personal key sent bare in `Authorization`; a refused login as HTTP 401 from `http.rs` (FIX 8611); the delivery's shape (`type`,
`action`, `data`, the flat `teamId`, `stateId`, `assigneeId`, the identifier from the team's key and the number) from
`webhook.rs`; a rate limit as a GraphQL error with `extensions.code` `RATELIMITED` (HTTP 400) from Linear's API
documentation as the builder knows it (not read from a page in this build: a second reader should check it).

## Decisions a reader should know
- THE ACCOUNT: the vault has one Linear account, `account_id()` = `Id::of(Purpose "linear.account", [b"api.linear.app"])`.
  It does not depend on the kept login's handle: the Owner keeps a login with `secret.put` bound to that id at
  `api.linear.app` for `linear.push` and `linear.pull` (a personal key: `Placement::Header("authorization")`, as Linear
  reads it bare); `linear.connect` keeps the handle; the frame's `LoginUse.account` and the push's envelope name the id.
- WHAT WAS APPROVED IS WHAT IS SENT: `linear.push` takes `PushArgs { task, task_version, link_generation, mapping,
  login }`, as `linear.mapping` answers them (`MappingSeen::push`). The body compares each with the live value when it
  runs (at once for the Owner's own call, which goes with no ask; after the yes for a held one, the same check) and
  refuses with `linear.task_edited`, `linear.link_rebound` or `linear.account_changed`. The fill is bound to the task's
  row at `task_version` and to the account id (`BoundEnvelope::of_row`).
- THE SETTLEMENT: a create is settled from what the answer proves (the issue's id, which must be the one the create
  asked for, its team, `updatedAt`, its text fields), read with the mapping the push was sent under (`pushed_under`
  on the link: the team and the mapping's digest; a mapping edited meanwhile reads the team sent and names no state or
  assignee). A state or an assignee the mapping does not name (Linear's default) is kept apart in `unmapped`, holds no
  hash, and never leaves the link pending.
- THE OWED PUSH: the port's entry `linear.task_changed` (reversible work, never held) marks the link owed, raises the
  link's count of changes told (`changes_told`, carried across a bind, an unbind and a mapping edit) and enqueues ONE
  piece of work per told change (kind `linear.push_owed`, key: the task and that count; an assign or a cancel
  changes no version of the task's row, and one kind and key is one work for ever). The work's try
  calls `linear.push`, which asks as a send; a try cannot wait, so it ends `gate.work_entry_guarded` (declared taken
  again) and the next try finds the same held push (the core's page 19, point 3); after the yes one create leaves.
- An inbound change moves no task: a status never authors an end (old `task_verb/linear_store.rs` 219 to 222: no
  `tasks.finish`, `fail` or `cancel`) and an assignee never sets the holder (the same file, 137 and 220: "Preserve ...
  every engine field"). The title alone revises the task's line (old `apply_issue_fields` set the label from it), by
  `tasks.revise` with `ReviseArgs.expected` from the last `TrackerChanged.edits`; `tasks` refuses the tracker's body
  every other verb (`tasks.not_owner`). The description, priority, assignee and status stand in the link's row as
  Linear's (`remote`); a change made only in Linear updates the link's mirror (`LinkRow.mirror`, the vault's hash it
  stood on) and is no clash; a clash is only where both sides moved the field since the base.
- THE UNDO OF `linear.unbind` AND `linear.mapping.edit` (for the reader of the brief): the brief declares unbind undone
  by `linear.bind` and the mapping edit by itself; the code declares both `Undo::Unstated`. An unbind and an unlink drop
  the link's watermarks, base hashes and clashes; a bind or an edit after them starts a link with no common base, so
  neither restores what was there and an undo by verb would promise more than it does. `linear.bind` stays undone by
  `linear.unbind`. The Owner sets `tasks.tracker.filler` to
  `linear` only once this run has landed (an earlier body revised with no `expected` and was refused).
- The pack holds the core's read power (`powers::READ`): a nested `tasks.get` has the pack in its chain of readers.
- The presets are the brief's: Owner and Admin bind, unbind and edit the mapping; a Member reads. `linear.connect` is
  in no preset: the Owner, who holds every power, connects the vault's one account
  (`with_tasks::an_admin_of_a_world_binds_there_but_does_not_connect_the_vaults_account`). A reconnect does not reset
  the pull's cursor (not built).
- `linear.unbind` and `linear.mapping.edit` declare their undo `Unstated`, as they really are: an unbind drops the
  link's baselines, so a bind after it does not restore them (the brief's `ByVerb` would not be true).
- `linear.pull_every` is published as the scheduler reads it: a trigger value, `Every { period_ms: 30000 }` (the
  brief's integer seconds is not a form the scheduler reads, `core-schedule` trigger.rs).
- A clash holds two hashes, never a value. The task's side of a field is read from `tasks.get`, so no word of a task
  is kept in a row of this pack.
- THE PULL keeps the old wire's paging INSIDE ONE SWEEP (old `oneiron-linear/src/source.rs` 18 and 205 to 237:
  `last`/`before`, each page's nodes reversed to oldest first, `hasPreviousPage` and `startCursor`). No cursor is kept
  across sweeps: a provider's opaque cursor need not hold the sort value, and the issue it names moves when it is
  updated. A finished sweep stores a checkpoint, the moment and the id of the newest update it read, and the next sweep
  asks only the issues with `updatedAt` at or after that moment (`updatedAt: { gte }`, as old `linear_sync/engine.rs`
  `inbound_already_seen` judged by the update moment); the update the checkpoint names exactly is not applied again,
  another issue at the same moment is. Proved against a connection that obeys the Relay rule: two pages read every
  issue once, oldest first; the checkpoint's own issue updated, the issue a kept cursor would name updated, and a
  newer issue are all read by the next sweep, and a sweep with nothing new reads nothing
  (`wire_shapes::a_sweep_reads_every_issue_once_and_the_next_reads_every_update_since_its_checkpoint`). Each change
  is applied by a nested `linear.apply` AT THE PLACE OF ITS LINK. The filter's type (`DateTimeOrDuration`) is
  written as the builder knows Linear's schema, not read from a schema file (SCHEMA).
- THE HEARING FALLBACK: the pack hears `tasks.task`, `tasks.fact` and `tasks.result` (NAMES[tasks], section 4) with
  the entry `linear.tasks_heard` (a job that hears, under its own power; class `standing_grant_work`, as the core
  asks of a hearing entry that writes). For a written or changed row it takes the task's id from the key's first 33
  bytes, reads the task through `tasks.get` AT THE HEARD ROW'S PLACE (the core's page 15), and marks a bound link
  that is not owed yet as the filler's entry marks it; a change it cannot read, or that names no link, is
  acknowledged with nothing done
  (`send::a_change_whose_fill_was_missed_is_marked_owed_by_the_hearing_of_the_task_kinds`: no filler named, a
  revise and an assign, a fact row only, each mark the push owed; nothing leaves, no ask). A bound link with NO
  issue yet is not marked by the hearing: a work the hearing enqueued would run at the hearing act's place, where
  the task's `tasks.get` and its `linear.push` are outside the place (need HEAR-WORK-AT-ROW-PLACE). Measured in the
  fourth mend run: with the hearing marking such a link and enqueuing its create's work, the work's `tasks.get` at
  the task's world answered `gate.outside_the_place`; the red test is kept by the lead for the run after the need.
- THE OWED PUSH NAMES ITS ROWS (landing 61): the work's `linear.push` call names the task's row and the link's in
  `ActInput::binds`, the two rows its request is made from; the Gate refused neither (`gate.named_row_not_seen` did
  not come). A task revised between the ask and the yes sends nothing under that yes, and the revise's own work asks
  again (`send::a_task_revised_between_the_ask_and_the_yes_ends_the_held_push_and_asks_again`).
- OWED WITHOUT AN ASK: while the pack sends only a create, a change of a task whose link holds its issue is marked
  owed in the link's row and enqueues no work; a work enqueued before the create ends when it finds the issue made.
  No ask of the Owner for an update that could never leave (`linear.no_atomic_compare`).
- THE SEND: only a CREATE leaves, under an issue id made from the link's create operation (one issue per link and
  generation). A linked issue is never written over (`linear.no_atomic_compare`, old `engine.rs` 379 to 386, `model.rs`
  472 to 503): the pack is create-only until Linear proves a conditional update. No look-up is declared (LOOKUP-BODY).
- What arrives is data: `linear.apply` refuses every act but the pack's own (`linear.not_own_pull`).
- ONE ROW OF `linear.issue` PER ISSUE ID holds the task that links it, written from the task's row. A released row still
  names its last task as its source: a bind of it to ANOTHER task is refused (`linear.issue_released`) until the core
  frees a key (ISSUE-KEY-RELEASE); the task that released it binds it again
  (`with_tasks::an_issue_released_by_one_task_is_not_bound_to_another_until_the_key_is_freed`). Two cases cannot be
  linked again today: an issue unbound by a task its next binder is not shown, and an issue whose task was erased.
- `linear.unbind` keeps the link's row, unbound, and raises its generation (`mapping_revision` only goes up).
- `EventRow.content` is always written: the row travels in the positional `ProvenancePage`.
- A push puts one row of `linear.pushed`, keyed by its act and written from the task's row: the outcome entry reads
  the link by that key, never by a scan of every link (old `linear_sync/mirror_event.rs` recorded by operation).

## The numbered fixes of the old PORT files
- ONE-1959 (`engine.rs`, `model.rs`: the base is Linear's value; the identity of an event never expires; a resolved
  clash is not brought back): `the_base_is_what_linear_holds_never_a_value_only_written_here`,
  `a_person_moving_one_side_off_the_clash_ends_it_and_a_stale_event_cannot_bring_it_back`, `a_replay_changes_nothing`.
  The event rows are the non-evicting history (one row per digest, never removed while the task stands).
- OF-427 C4 (`webhook.rs`: a delivery id names one body): `one_delivery_id_names_one_content`; the body refuses
  `linear.delivery_reused`. FIX 5971 (an id not yet recorded may come again with another body, re-signed) holds by
  construction: nothing is recorded before the apply.
- FIX 6837 (each failed push of a pass reported): each owed revision is its own piece of work, whose tries and ends the core keeps.
- FIX 8788, 8610 (a mutation waits its turn, it is not refused): the rate wait is the core's; a full window leaves the
  pull's page and a failed push owed for a later pass.
- FIX 2680 (`codec.rs`, the side table's legacy lift): falls away with the side tables.
- FIX 14534 rule 4, FIX 3520, FIX 4696 (`mirror_event.rs`: the words of an event and its writer forgotten): an event row
  of this pack holds no word and names no writer (the writer is the core's stamp on the row).
- FIX 8611 (`http.rs`, DROP: a 401 ran nothing): `a_refused_login_a_rate_limit_and_a_failure_answer_as_linear_documents_them`.

## What stays after an erase
Nothing of this pack's that names the task: the link, event, issue and push rows are written from the task's row (the
issue's key then stays shut: the issue cannot be linked again, ISSUE-KEY-RELEASE). `linear.cursor` (team id and
Linear's page cursor) and `linear.account` (a login handle) hold no content of people and stay.

## NOT DONE
- THE PROOF THROUGH THE BASE HOST of the inbound title, assignee and status with the real `tasks` and
  `tasks.tracker.filler` naming this pack: written, and red only because the pull's `POST /graphql` is refused
  `gate.read_outside_not_a_read` (G27; `linear.apply` is reached by the pull alone). It goes in when G27 lands: an
  inbound title revises the line at the told number; after an owner's edit not yet told, an inbound title changes
  nothing and stays in the link; an inbound assignee and a status of cancelled or done move no task.
- THE MISSED FILL OF A TASK NEVER PUSHED (the last reading's MED, READY line 8): a bound task with no issue whose fill
  was missed does not leave by the hearing (need HEAR-WORK-AT-ROW-PLACE). Its mend, once the need lands: the
  hearing marks a bound link with no issue too, and the create's work takes ONE key whoever enqueues it (the link's
  create operation, the hashes of the fields as `tasks` gives them, the link's count of journalled pushes), so a
  change told and heard asks once.
- TWO COPIES OF THE VAULT (HOME-MACHINE-CLAIM): a bind, a release and a person's push are decided on the machine they
  are called on; two joined copies can bind two tasks to one issue before they exchange, or journal two pushes of one
  link. The owed push runs as work, which the core runs on one machine. No test pairs a second machine yet.
- A team change between two firings of the pull (A, then B, then A) keeps A's cursor: nothing acts at a Setting's
  change but a job's arming (SETTING-CHANGE-AT).
- SCHEMA: Linear's own `schema.graphql` was not at hand (no host but loopback). The paging is the old wire's. If the
  schema says a `last`/`before` page comes oldest first, the `.rev()` of `Mapping::read_page` goes and the order check
  stays; if it names `endCursor` as the next `before`, the continuation reads it instead of `startCursor`; if the
  filter on `updatedAt` takes another type than `DateTimeOrDuration`, the query's variable says it.
- The module for `tool-connectors`.
- Sentence 7's second half at run time (no Grant or charge changed).
- From the second reading, MED: the task's snapshot compare (old `engine.rs` 175 to 212, 352 to 358), the delivery's
  raw-body digest and ignored record (G5), provenance paging by (time, event key),
  the kept answer of a replayed push, the cursor across an interrupted page, a held move of `tasks`, a 429's
  `Retry-After` (SHARE-REFUSAL-BODY, CHAN-R6), an outcome "not confirmed" (final at the Gate), the reset of the
  cursor at a reconnect, an issue identifier that changes, priority both ways, an unassigned issue, the mapping edit's intent key,
  the class of `linear.apply` (a ruling is asked), the unbind's watermark. LOW: the unused `Inbound.operation` and `LinkRow.last_direction`.

## Names others lean on
None lean on it. Its send verb is `linear.push` (`PushArgs`); it fills `tasks.tracker` with `linear.task_changed`; its
kinds are heard by nobody; the account id is `account_id()`. The full list: `NAMES.md` of the builder's hand-in.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A push approved under one kept login leaves only under that login; a login connected after the ask refuses the push. Guard: `tests/linear/main.rs::send::a_push_approved_under_one_login_leaves_only_under_that_login`. Break: in `src/body.rs`, `push`, `if self.login(view)? != args.login {` becomes `if false && self.login(view)? != args.login {`.

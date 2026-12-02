# pack-linear: notes of the first build and of the mend run of its second reading

- Lines of Rust (tests apart): 2,131 (`src/` without `tests.rs`), of which 290 are the forms of `tasks` spelled again
  (`tasks_forms.rs`). Tests: 546 lines (`src/tests.rs`, `tests/linear/`). The old code it stands for: 6,803 lines
  (11,919, less 3,456 dropped and 1,660 of tests). The mend run added 145 lines of code net (the issue key, the place
  of the pulled apply, the call of `tasks.revise`, the pending and send rules) after taking out the update's shape and
  the look-up reader.
- `cargo check -p pack-linear` after a one-line edit: 0.70, 0.82, 0.70 s on the builders' machine (load 79 to 87 on
  30 threads). `cargo test -p pack-linear`: 1.8 to 4.4 s warm; `tools/test_change.py`: build 5.5 s, run 1.6 s, 21 tests.
- One outside crate beside mail's: `chrono` `=0.4.45`, no default feature, `alloc` (the old wire read `updatedAt` with
  `DateTime::parse_from_rfc3339`); it is already in the lock file for mail, so its first build cost nothing here.

## The gate (the brief, section 6)

sentence | state | test, or the need
---|---|---
1. A task bound to a new issue: one push creates the issue through one request of class `send`; the receipt names the host; the link holds both watermarks and the field hashes | NOT PASSED | not proved through the host in this run (it needs a kept login and the stand-in at `api.linear.app` through `Build::reaching`; `tasks` has landed). Built: the create is asked under the id of the link's create operation (`a_create_asks_for_one_issue_per_link_and_the_answer_is_read_in_the_gates_frame`); the send is bound to the task's row (`BoundEnvelope::of_row`); the outcome is read in the Gate's frame and settles only on the issue id the create asked for.
2. The pull applies a change through the verbs of `tasks`; our own push coming back is a no-op; a clash overwrites neither | NOT PASSED | G27 (the pull's query), TRACKER-MOVES (the pull's actor is not the task's owner or holder: `tasks.revise`, `tasks.cancel`, `tasks.finish` refuse it). The merge's rules pass as pure tests (`merge_rules::*`); the apply is called at the link's place.
3. After a close, a reopen and a tick the pull runs once from the stored cursor; a replay writes no second event and sends nothing twice | NOT PASSED | G27, LOOKUP-BODY. Pure: `a_replay_changes_nothing`, `a_create_already_journalled_is_not_sent_twice`; the mutation declares no look-up (`no_operation_declares_a_look_up_or_a_safe_repeat`), so an unknown outcome stays unknown and is never sent again.
4. A delivery whose signature fails writes nothing; one for an unlinked issue is `ignored` and creates, deletes and relinks nothing | NOT PASSED | G5 (the host's proved door) and G27 (a pull through the stand-in). A change handed in by any caller is refused: `gate::a_change_handed_in_by_a_caller_is_refused_the_pull_alone_applies`.
5. A Member who cannot read the task reads neither its link, nor its events, nor its provenance | PASSED | `with_tasks::a_member_who_cannot_read_the_task_reads_neither_its_link_nor_its_provenance` (against the real `tasks`: a task of another world is `linear.no_such_task` to the Member at his world for `linear.mapping` and `linear.provenance`, and needs a power he lacks there; his own task's link is read as the control). The key of an issue keeps a hidden task's issue from a second bind: `with_tasks::an_issue_a_hidden_task_links_cannot_be_bound_again`.
6. Erasing the task removes its link and its events; no field value stays in a row of this pack | PART | link and issue row PASSED: `with_tasks::before_the_erase_the_link_and_its_issue_row_are_stored`, `with_tasks::erasing_the_task_removes_its_link_and_its_issue_row` (the Owner's erase through the core, then a scan of every stored row). Events NOT PASSED: EDIT-TASKS-GET (a mapping edit, the only event a test can make without G27, is refused by its inner `tasks.get`). The rows hold ids, hashes and states only.
7. The losses: a planted secret meets the core's scan before the push leaves and the key reaches no row, body or receipt; no verb spends, deletes a task or touches a Grant | NOT PASSED | first half: not proved through the host (as sentence 1); second half: `tests::no_verb_spends_deletes_a_task_or_touches_a_grant` reads the declaration only, which the second reading rightly calls no proof of what runs.

What every pack owes: installed with no step by hand (`every_pack::linear_is_installed_and_its_pull_runs_with_no_step_by_hand_and_does_nothing_with_no_team`);
close, reopen, tick (`every_pack::after_a_close_a_reopen_and_a_tick_the_pull_runs_again_with_the_same_result`); a second
reader (`every_pack::a_person_with_no_role_is_refused_and_a_member_holds_only_the_reads`, half: the task he may not see
needs `tasks`); the erase with the body switched off: NOT DONE. Against the real `tasks` (a dev-dependency since the
mend run): `with_tasks::an_unbind_keeps_the_link_unbound_and_a_rebind_is_a_new_generation`,
`with_tasks::an_issue_a_hidden_task_links_cannot_be_bound_again`,
`with_tasks::the_forms_of_tasks_this_pack_spells_are_the_real_packs_byte_for_byte`.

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
`orderBy: updatedAt`, the nodes reversed to oldest first, `hasPreviousPage` and `startCursor`), the issue fields and
the page's `pageInfo` from old `oneiron-linear/src/source.rs` lines 18 and 205 to 237, exactly; the provider's own
schema was NOT read in this build (no host but loopback; the old pinned schema fixture is not in the old tree given to
builders), so the paging direction stands as the old wire had it and a reader with Linear's `schema.graphql` decides
it; `Issue.priority` is read as a whole `Float`; the create mutation, `IssueCreateInput.id` and `success` from
`egress.rs`; a refused login as HTTP 401 from `http.rs` (FIX 8611); the delivery's shape (`type`,
`action`, `data`, the flat `teamId`, `stateId`, `assigneeId`, the identifier from the team's key and the number) from
`webhook.rs`; a rate limit as a GraphQL error with `extensions.code` `RATELIMITED` (HTTP 400) from Linear's API
documentation as the builder knows it (not read from a page in this build: a second reader should check it).

## Decisions a reader should know
- The port's entry is `linear.task_changed`, not `linear.push`: the published names of `tasks` require an entry of
  class reversible work that is never held. It marks a push owed on the link (on `Gone` it leaves the link unbound and
  releases its issue; it deletes nothing) and sends nothing. `tasks` fills it with no `PortCall::at(place)` (its
  `body/tracker.rs`), so the entry runs at the vault's level and reads no link at a task's place: a line for the lead. `linear.push` is the send; a pass that calls it for owed links is not built (see NOT DONE).
- The login: `linear.connect` keeps the handle of a login the Owner kept with Secret in `linear.account` (the brief
  named no place for it). The frame's account id is the handle itself.
- A clash holds two hashes, never a value. The task's side of a field is read from `tasks.get` (title: the line;
  description: the brief's objective; priority: none, `tasks` keeps none; assignee: the id in hex; status: the state's
  name), so no word of a task is kept in a row of this pack.
- The task revision of the repeat key is the link's own count of told changes (`TaskSeen` carries no revision).
- An inbound change Linear wins on title, description or priority is kept as a clash (need NEW); on assignee and status
  it calls `tasks.assign`/`tasks.reassign`, `tasks.finish`, `tasks.cancel`, and a refusal of `tasks` also leaves a clash.
- The pull reads ONE page per firing (the old pass read up to a bound of pages and failed when not caught up) and
  keeps the cursor when no earlier page remains, as the old pass did. Each change is applied by a nested call of
  `linear.apply` AT THE PLACE OF ITS LINK (found by the issue's key); a change no link names is ignored with no call.
- The send (rulings 1 and 3 of the mend run): only a CREATE leaves. Its issue id (`IssueCreateInput.id`, a UUID of
  version 4 form) is made from the link's create operation (`merge::create_operation`: the task and the link's
  generation), so a retry, a second call or a second machine ask for one issue. A linked issue is never written over:
  Linear compares nothing before `issueUpdate`, and the old engine refused an update with no atomic comparison
  (`linear_sync/engine.rs` 379 to 386, `model.rs` 472 to 503), so the push refuses it (`linear.no_atomic_compare`);
  a held clash refuses (`linear.clash_open`). The fill is bound to the task's row (`BoundEnvelope::of_row`). The port
  declares NO look-up until LOOKUP-BODY: an unknown outcome stays unknown and the Owner is asked; nothing is read as
  "not there". While a push is pending, an unbind and a mapping edit refuse (`linear.push_pending`).
- What arrives is data: `linear.apply` refuses every act but the pack's own (`linear.not_own_pull`); a change of
  another team, or whose identity differs from the link's, merges nothing; a change never replaces the link's issue
  identity; a late push answer keeps the hashes and clashes of a newer inbound event.
- A mapping edit's intent key (old facade) is the Gate's: a repeat of the call answers the kept answer by the act's
  id. A bind or a link names an issue of the team `linear.team` names (a team must be set; id and identifier not
  blank, the id at most 128 bytes), that no other task links: ONE ROW OF `linear.issue` PER ISSUE ID holds the task
  that links it (old `task_verb/linear_store.rs` lines 252 and 277), written from the task's row. A put over a row the
  caller is not shown is refused by Memory and names no task. Limits (need ISSUE-KEY-RELEASE): a released row stays
  hidden to whoever is not shown its task, and the key of a task's erased row stays shut for good (the core's page 18),
  so such an issue is not linked again; never two tasks on one issue.
- `linear.apply` is declared `OneWay`, as the brief says (it may call `tasks.cancel`); see LEAD L9.
- `linear.unbind` keeps the link's row, unbound (no plain delete of a travelling row), and raises its generation
  (`mapping_revision` only goes up: an old expected revision never reads as current again).

## The numbered fixes of the old PORT files
- ONE-1959 (`engine.rs`, `model.rs`: the base is Linear's value; the identity of an event never expires; a resolved
  clash is not brought back): `the_base_is_what_linear_holds_never_a_value_only_written_here`,
  `a_person_moving_one_side_off_the_clash_ends_it_and_a_stale_event_cannot_bring_it_back`, `a_replay_changes_nothing`.
  The event rows are the non-evicting history (one row per digest, never removed while the task stands).
- OF-427 C4 (`webhook.rs`: a delivery id names one body): `one_delivery_id_names_one_content`; the body refuses
  `linear.delivery_reused`. FIX 5971 (an id not yet recorded may come again with another body, re-signed) holds by
  construction: nothing is recorded before the apply.
- FIX 6837 (each failed push of a pass reported): falls away with the pass, which is not built (LEAD L4).
- FIX 8788, 8610 (a mutation waits its turn, it is not refused): the rate wait is the core's; a full window leaves the
  pull's page and a failed push owed for a later pass.
- FIX 2680 (`codec.rs`, the side table's legacy lift): falls away with the side tables.
- FIX 14534 rule 4, FIX 3520, FIX 4696 (`mirror_event.rs`: the words of an event and its writer forgotten): an event row
  of this pack holds no word and names no writer (the writer is the core's stamp on the row).
- FIX 8611 (`http.rs`, DROP: a 401 ran nothing): `a_refused_login_a_rate_limit_and_a_failure_answer_as_linear_documents_them`.

## What stays after an erase
Nothing of this pack's that names the task: the link, event and issue rows are written from the task's row (the
issue's key then stays shut: the issue cannot be linked again). `linear.cursor`
(team id and Linear's page cursor) and `linear.account` (a login handle) hold no content of people and stay.

## NOT DONE
- Through the host: sentences 1 and 7 (a kept login and the stand-in at `api.linear.app` through
  `Build::reaching`); the erase with the body switched off; sentence 6's events (EDIT-TASKS-GET).
- A person's `linear.mapping.edit` (and `linear.push`) read the task by a nested `tasks.get`, which answers
  `tasks.no_such_task` for a task at the act's own place (EDIT-TASKS-GET, the lead's line); a frame that names the
  place is refused for a person's act (`pack.input_frame`). The pack's own acts name the place (`tasks_input`).
- The paging direction against Linear's own schema (the reading's line on `wire.rs`): not readable here.
- A pass that pushes owed links (LEAD L4), the hearing of `tasks.*` (CHOICE[linear-trigger]), the module for
  `tool-connectors` (CHOICE[linear-module]).
- An outcome nobody confirmed leaves the link pending until the Owner settles it; no verb of the pack settles it.
- The stand-in service on loopback: no test can reach it until G27 lets the pull's query leave.

## Names others lean on
None lean on it. Its send verb is `linear.push`; it fills `tasks.tracker` with `linear.task_changed`; its kinds are
heard by nobody. The full list: `NAMES.md` of the builder's hand-in.

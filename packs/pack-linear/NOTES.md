# pack-linear: notes of the first build

- Lines of Rust (tests apart): 1,986 (`src/` without `tests.rs`), of which 268 are the forms of `tasks` spelled again
  (`tasks_forms.rs`). Tests: 405 lines (`src/tests.rs` 304, `tests/linear/` 101). The old code it stands for: 6,803
  lines (11,919, less 3,456 dropped and 1,660 of tests).
- `cargo check -p pack-linear` after a one-line edit: 0.70, 0.82, 0.70 s on the builders' machine (load 79 to 87 on
  30 threads). `cargo test -p pack-linear`: 1.8 to 4.4 s warm; `tools/test_change.py`: build 5.5 s, run 1.6 s, 21 tests.
- One outside crate beside mail's: `chrono` `=0.4.45`, no default feature, `alloc` (the old wire read `updatedAt` with
  `DateTime::parse_from_rfc3339`); it is already in the lock file for mail, so its first build cost nothing here.

## The gate (the brief, section 6)

sentence | state | test, or the need
---|---|---
1. A task bound to a new issue: one push creates the issue through one request of class `send`; the receipt names the host; the link holds both watermarks and the field hashes | NOT PASSED | needs a task: the `tasks` pack is not on this branch (TASKS-LANDING). Built: `linear.push` journals one mutation; `linear.push.outcome` settles the link on the issue Linear's answer names.
2. The pull applies a change through the verbs of `tasks`; our own push coming back is a no-op; a clash overwrites neither | NOT PASSED | G27 (the pull's query), NEW (no edit verb for title, description, priority), TASKS-LANDING. The merge's rules pass as pure tests (`merge_rules::*`).
3. After a close, a reopen and a tick the pull runs once from the stored cursor; a replay writes no second event and sends nothing twice | NOT PASSED | G27, LOOKUP-BODY, TASKS-LANDING. Pure: `a_replay_changes_nothing`, `a_create_already_journalled_is_not_sent_twice`, `a_look_up_proves_a_create_by_its_own_id_and_never_reads_not_there`.
4. A delivery whose signature fails writes nothing; one for an unlinked issue is `ignored` and creates, deletes and relinks nothing | PART | second half PASSED: `gate::a_delivery_for_an_unlinked_issue_is_ignored_and_creates_deletes_and_relinks_nothing`; first half NOT PASSED: G5.
5. A Member who cannot read the task reads neither its link, nor its events, nor its provenance | NOT PASSED | TASKS-LANDING. Built: link and event rows are written naming the task's row as source (`ReadersOfSources`); the reads ask the view for the task first.
6. Erasing the task removes its link and its events; no field value stays in a row of this pack | NOT PASSED | TASKS-LANDING. Built: the rows name the task as source; they hold ids, hashes and states only.
7. The losses: a planted secret meets the core's scan before the push leaves and the key reaches no row, body or receipt; no verb spends, deletes a task or touches a Grant | PART | second half PASSED: `tests::no_verb_spends_deletes_a_task_or_touches_a_grant`; first half NOT PASSED: TASKS-LANDING.

What every pack owes: installed with no step by hand (`every_pack::linear_is_installed_and_its_pull_runs_with_no_step_by_hand_and_does_nothing_with_no_team`);
close, reopen, tick (`every_pack::after_a_close_a_reopen_and_a_tick_the_pull_runs_again_with_the_same_result`); a second
reader (`every_pack::a_person_with_no_role_is_refused_and_a_member_holds_only_the_reads`, half: the task he may not see
needs `tasks`); the erase with the body switched off: NOT DONE (TASKS-LANDING).

## The old lines each piece stands for

piece | old files (lines) | new
---|---|---
PORT the merge both ways | `linear_sync/engine.rs`, `model.rs`, `codec.rs` (1,439) | `merge.rs` 231, the row forms of `forms.rs`
PORT the webhook's half and the event rows | `linear_sync/webhook.rs`, `mirror_event.rs` (756) | `Mapping::read_delivery` in `wire.rs`, `apply` in `body.rs`, `EventRow`
REWRITE the declaration, kinds and doors | `linear_sync/mod.rs`, `tables.rs`, `facade.rs`, `facade_types.rs`, `storage_codec.rs`, `task_verb/linear_store.rs`, `store/linear_*`, `api/facade/linear_doors.rs`, the verb-wire and records folders (1,894) | `lib.rs`, `declaration.rs`, `forms.rs`, the link verbs of `body.rs`
REWRITE the pull job and the push | `oneiron-server/src/linear_host.rs` and its folder, `api/linear_push.rs`, `config/linear.rs` (1,890) | `push`, `push_outcome`, `pull` of `body.rs`, the six keys
REWRITE the requests to Linear | `oneiron-linear/src/source.rs`, `egress.rs`, `webhook.rs`, `lib.rs` (633) | `wire.rs` 250
REWRITE the owner's title edit, as cases | `task_verb/mirror_edit.rs` (191) | `edit_mapping` of `body.rs`

Where each answer of the stand-in comes from (for the tests that will run against one): the page query, the issue
fields and the page's `pageInfo` from old `oneiron-linear/src/source.rs`; the create and update mutations and
`success` from `egress.rs`; a refused login as HTTP 401 from `http.rs` (FIX 8611); the delivery's shape (`type`,
`action`, `data`, the flat `teamId`, `stateId`, `assigneeId`, the identifier from the team's key and the number) from
`webhook.rs`; a rate limit as a GraphQL error with `extensions.code` `RATELIMITED` (HTTP 400) from Linear's API
documentation as the builder knows it (not read from a page in this build: a second reader should check it).

## Decisions a reader should know
- The port's entry is `linear.task_changed`, not `linear.push`: the published names of `tasks` require an entry of
  class reversible work that is never held. It marks a push owed on the link (or deletes the link on `Gone`) and sends
  nothing. `linear.push` is the send; a pass that calls it for owed links is not built (see NOT DONE).
- The login: `linear.connect` keeps the handle of a login the Owner kept with Secret in `linear.account` (the brief
  named no place for it). The frame's account id is the handle itself.
- A clash holds two hashes, never a value. The task's side of a field is read from `tasks.get` (title: the line;
  description: the brief's objective; priority: none, `tasks` keeps none; assignee: the id in hex; status: the state's
  name), so no word of a task is kept in a row of this pack.
- The task revision of the repeat key is the link's own count of told changes (`TaskSeen` carries no revision).
- An inbound change Linear wins on title, description or priority is kept as a clash (need NEW); on assignee and status
  it calls `tasks.assign`/`tasks.reassign`, `tasks.finish`, `tasks.cancel`, and a refusal of `tasks` also leaves a clash.
- The pull reads ONE page per firing (the old pass read up to a bound of pages and failed when not caught up) and
  keeps the cursor when no earlier page remains, as the old pass did. Doubted: the old query reads `last`/`before`, so
  a kept cursor reads older issues; a second reader should check the old pass against Linear's ordering.
- An unknown outcome (the lead, 05:06): a create is sent under an issue id of our own (`issue_id_of(cx.act)`, Linear's
  `IssueCreateInput.id`, a UUID of version 4 form), and `read_look_up` reads the issue found under that id as the
  create's answer. An update's look-up, a not-found and a failure answer "cannot tell" (the Owner is asked); nothing is
  read as "not there", so nothing is sent again. The look-up's body (`look_up_body`) waits for LOOKUP-BODY: until then
  the push names no look-up and the host asks its own question. The create's `id` field is from Linear's schema as the
  builder knows it (not read from a page in this build: a second reader should check it).
- A mapping edit's intent key (old facade) is the Gate's: a repeat of the call answers the kept answer by the act's
  id. A bind or a link names an issue of the team `linear.team` names, that no other task links (old rule).
- `linear.apply` is declared `OneWay`, as the brief says (it may call `tasks.cancel`); see LEAD L9.
- `linear.unbind` and `linear.mapping.edit` are declared `Unstated`, not as each other's undo (the brief said ByVerb):
  an unbind drops the watermarks and hashes, and no bind restores them.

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
Nothing of this pack's that names the task: the link and event rows are written from the task's row. `linear.cursor`
(team id and Linear's page cursor) and `linear.account` (a login handle) hold no content of people and stay.

## NOT DONE
- Every gate test that needs a task: waits for `tasks` on this branch (dev-dependency `pack-tasks`).
- The byte comparison of one request and one answer of `tasks.tracker.changed` with `pack_tasks::forms`: waits for the
  same landing. Checked by hand instead, as text: the 23 forms of `tasks_forms.rs` are field for field those of
  `packs/pack-tasks/src/forms.rs` on the branch `fo/tasks` at 6ab3d39e (its `state.rs` has another, private
  `ResultSeen`).
- A pass that pushes owed links: the pull job could call `linear.push` for each (a held send would leave it owed);
  not built in this run.
- Hearing `tasks.task`, `tasks.fact`, `tasks.result` (CHOICE[linear-trigger]): the port's call is the trigger; the
  hearing would only catch a missed call.
- The later module for `tool-connectors` (CHOICE[linear-module]).
- The stand-in service on loopback: no test can reach it until G27 lets the pull's query leave.

## Names others lean on
None lean on it. Its send verb is `linear.push`; it fills `tasks.tracker` with `linear.task_changed`; its kinds are
heard by nobody. The full list: `NAMES.md` of the builder's hand-in.

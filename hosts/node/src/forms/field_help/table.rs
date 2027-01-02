//! Field descriptions by registered form name, in binary search order.

use super::FormFieldDocs;

const TURN_WAKE: &str = "a wake whose cause is a turn: talk.read.asks gives the turn \
    with its room, its message ids and its words";
const NOTE_KIND: &str = "one of the vault's standing note kinds; notes.kind.list lists them";
const NOTE_LEVEL: &str =
    "visibility: writer_only, relationship, vault, or explicit_only (read by name, not private)";
const EXTRACTION: &str =
    "when the Dreamer may extract from the note: allowed, after_seal, private_only or disabled";
const RETENTION: &str =
    "durable, session_sealed at run end, or archive_after_days with a positive day count";
const DAYS: &str = "give a positive count only with retention archive_after_days; otherwise omit";
const ROOM: &str = "room id of the conversation";
const OBJECTIVE: &str = "what the work must achieve";
const INTENT: &str = "why the work matters";
const LIMITS: &str = "constraints the work must respect";
const READ_FIRST: &str = "handles of what to read first, not pasted text";
const DONE_MEANS: &str = "conditions the result must meet";
const ASK_WHEN: &str = "when to stop and ask for guidance";

/// The words added by [`super::super::Forms::schema`], checked against all linked forms at home.
pub const FIELD_DOCS: &[FormFieldDocs] = &[
    (
        "dispatch.form.advance",
        &[
            (
                "cause",
                "held task cause; give either cause or wake, not both",
            ),
            (
                "wake",
                "Task with its cause or Room with its room and current head turn; omit cause",
            ),
            ("wake.Room.room", "room id of the wake"),
            ("wake.Room.turn", "turn id of the room's current head"),
            (
                "expected",
                "number of steps already landed for this run; start at 0",
            ),
            (
                "facet_id",
                "facet the room turn names (lab of @mira:lab); omit for none",
            ),
        ],
    ),
    (
        "dispatch.form.inbox",
        &[
            ("", TURN_WAKE),
            ("agent", "agent id whose wakes to read, oldest first"),
            (
                "cursor",
                "omit or give [] at first; then pass back the entire cursor from the last page",
            ),
            ("cursor.at", "last wake time returned for this machine"),
            ("size", "maximum wakes on this page, 1 to 100; default 100"),
        ],
    ),
    (
        "dispatch.form.spawn",
        &[
            (
                "definition",
                "saved agent definition id; omit to fork from your own definition",
            ),
            (
                "version",
                "version of the named definition; omit for its newest version",
            ),
            (
                "kind",
                "fork kind used to select a template; defaults to solo for a fork",
            ),
            ("template", "named template for this fork"),
            ("one_shot", "definition changes for this fork only"),
            ("need", "name of the need the child will serve"),
            (
                "prompt",
                "row key of the child's instructions, not the text itself",
            ),
            ("narrowing", "limit the child to these verbs and places"),
            (
                "id",
                "repeat key for this start; reuse only with the same arguments",
            ),
            ("context", "changes to the context this child receives"),
        ],
    ),
    (
        "dispatch.form.wake",
        &[
            ("agent", "agent id to wake"),
            ("cause", TURN_WAKE),
            ("cause.kind", "kind of the row that caused the wake"),
            ("cause.row", "row key of the cause"),
            ("line", "row key of the line to pass to the run"),
            (
                "class",
                "0 Interrupt, 1 Steer, 2 FollowUp (default), 3 Digest",
            ),
            ("job", "job code to record with the wake"),
            (
                "from",
                "source row key if different from the cause, such as the task of a report",
            ),
            (
                "facet_id",
                "facet to wake the agent as (lab of @mira:lab); omit for none",
            ),
        ],
    ),
    (
        "notes.form.create_args",
        &[
            ("kind", NOTE_KIND),
            ("title", "display title; it need not be unique"),
            ("text", "Markdown body of the note"),
            ("tags", "labels to filter by with notes.list; omit for none"),
            ("about", "entity ids the note is about"),
            ("overrides", "change the kind's defaults for this note only"),
            ("overrides.extraction", EXTRACTION),
            ("overrides.level", NOTE_LEVEL),
            ("overrides.retention", RETENTION),
            ("overrides.archive_after_days", DAYS),
            (
                "source",
                "how the words were obtained; defaults to Observed",
            ),
            (
                "written_from",
                "row keys the words came from; omit for your own words",
            ),
            (
                "origin",
                "stable bytes for this note; retry with the same origin to avoid duplicates",
            ),
        ],
    ),
    (
        "notes.form.edit_args",
        &[
            ("note", "note id to edit, not its title or version pin"),
            (
                "text",
                "whole replacement Markdown body, not a patch; title and tags stay unchanged",
            ),
        ],
    ),
    (
        "notes.form.find_args",
        &[
            ("words", "search words for the note title and text"),
            ("kind", NOTE_KIND),
            ("count", "maximum matches to return, best first"),
        ],
    ),
    (
        "notes.form.kind_args",
        &[
            (
                "kind",
                "kind key to register: 1 to 128 lowercase ASCII letters, digits or ._/-; \
                 a pack uses <pack>/<tag>",
            ),
            ("name", "display name for this note kind"),
            ("extraction", EXTRACTION),
            ("level", NOTE_LEVEL),
            ("retention", RETENTION),
            ("archive_after_days", DAYS),
        ],
    ),
    (
        "notes.form.list_args",
        &[
            ("kind", NOTE_KIND),
            ("tag", "one tag the note must carry"),
            ("about", "entity id the note must be about"),
            (
                "count",
                "maximum notes to return; omit for the default, or the maximum with since",
            ),
            (
                "order",
                "newest first by first version (written, the default) or latest version (edited)",
            ),
            (
                "since",
                "include notes created or edited at or after this time",
            ),
            ("approved_only", "return only currently approved notes"),
            (
                "include_above",
                "also include notes from places above the call's place",
            ),
            ("exclude_writer_only", "omit notes private to their writer"),
        ],
    ),
    (
        "talk.form.ask_again_args",
        &[
            ("room", ROOM),
            ("ask", "ask the author to continue or remake a turn"),
            ("ask.turn", "turn id to ask about, not a message id"),
            (
                "ask.how",
                "GoOn for an incomplete turn, MakeAgain for a new version",
            ),
        ],
    ),
    (
        "talk.form.head_move_args",
        &[
            ("room", ROOM),
            (
                "from",
                "turn id of the head you read, or null if none; a changed head refuses the move",
            ),
            ("to", "turn id to use as this machine's new head"),
        ],
    ),
    (
        "talk.form.post_args",
        &[
            (
                "placing",
                "head, thread, continues and regenerates take turn ids; answers: message id",
            ),
            ("placing.room", ROOM),
            (
                "placing.head",
                "turn id to follow; null for an empty room, trunk turn for a first thread reply",
            ),
            (
                "placing.thread",
                "turn id of the trunk turn the thread hangs from; omit to post on the trunk",
            ),
            (
                "placing.continues",
                "turn id of the writer's own incomplete turn only; append without a new turn",
            ),
            (
                "placing.regenerates",
                "turn id of your own turn to remake; the old turn stays",
            ),
            (
                "placing.answers",
                "message id being answered, not its turn id",
            ),
            (
                "placing.addressed",
                "room members by Person id or Handle; give [] to address nobody",
            ),
            (
                "placing.once_for",
                "limit answers to a turn by Author or across All authors",
            ),
            ("placing.once_for.turn", "turn id to answer once"),
            (
                "placing.once_for.scope",
                "Author for one answer by you, All for one answer in all",
            ),
            (
                "placing.started_session",
                "session id of a child run this turn started",
            ),
            (
                "parts",
                "ordered text or file parts; quote.message takes a message id",
            ),
            ("parts.text", "words of this message; omit for a file part"),
            (
                "parts.quote",
                "range of an earlier message to quote alongside this text",
            ),
            (
                "parts.quote.message",
                "message id to quote, not the turn id",
            ),
            (
                "parts.quote.start",
                "first Unicode scalar to quote (zero-based)",
            ),
            (
                "parts.quote.end",
                "Unicode scalar index just past the quote",
            ),
            (
                "end",
                "Complete to finish the turn, Incomplete to leave it open for continuation",
            ),
            (
                "level",
                "sensitivity band: 0 public, 1 private (default), 2 sensitive, 3 restricted; \
                 sources may raise it",
            ),
        ],
    ),
    (
        "talk.form.read_room_args",
        &[
            ("room", ROOM),
            (
                "after",
                "turn id or unchanged cursor from the previous page; resume in the same order",
            ),
            ("rows", "maximum turns, 1 to 256; default 256"),
            (
                "order",
                "OldestFirst (default) or NewestFirst to page back from the latest turn",
            ),
            (
                "limit",
                "preview bytes per message; 0 for the first line only, omit for full turns",
            ),
            (
                "exchange",
                "include each turn's exchange; omit limit to get exchanges",
            ),
        ],
    ),
    (
        "tasks.form.create_args",
        &[
            ("line", "one-line summary of the task"),
            (
                "role",
                "Task, Goal, Milestone or Habit; use tasks.ask or tasks.checkin otherwise",
            ),
            ("brief", "work instructions and acceptance criteria"),
            ("brief.objective", OBJECTIVE),
            ("brief.intent", INTENT),
            ("brief.limits", LIMITS),
            ("brief.read_first", READ_FIRST),
            ("brief.done_means", DONE_MEANS),
            ("brief.ask_when", ASK_WHEN),
            (
                "parent",
                "parent task id: a Goal for a Milestone, a Milestone for a Task; omit for a root",
            ),
            (
                "waits_on",
                "task ids that must have results before this task is ready; [] for none",
            ),
            ("due", "future deadline; required for a watcher"),
            ("type_ref", "task type id from task-types"),
            (
                "assignee",
                "person id on the project roster; omit to leave unassigned",
            ),
            (
                "open_to_take",
                "allow someone to take the task; omit to use tasks.open_to_take",
            ),
            (
                "watch",
                "true for an automatic result at due time; give no assignee or reviewer then",
            ),
            ("origin", "thread or message id the task came from"),
            ("written_from", "source row keys for the task"),
            (
                "caller_key",
                "reuse these bytes at the same place as the same maker to avoid a duplicate task",
            ),
            (
                "reviewer",
                "person id to accept or return the result before the task ends",
            ),
            (
                "accept_after_ms",
                "positive wait before automatic acceptance; only with a reviewer",
            ),
            (
                "short_name",
                "optional display label, at most 40 characters on one line",
            ),
            (
                "expected",
                "checkpoint of the task and program tables at this place",
            ),
        ],
    ),
    (
        "tasks.form.list_args",
        &[
            ("asked", "person id to filter open asks and assignments by"),
            ("origin", "thread or message id the tasks came from"),
            ("role", "return only tasks with this role"),
            ("live_only", "leave out tasks that ended"),
            (
                "count",
                "maximum tasks on this page; 0 uses tasks.list.default_count",
            ),
            ("after", "task id returned as next by the previous page"),
            (
                "ready_only",
                "only open tasks ready to take, by priority unless newest_first",
            ),
            (
                "newest_first",
                "order by creation time, newest first, before paging",
            ),
        ],
    ),
    (
        "tasks.form.report_args",
        &[
            ("task", "task id you hold"),
            ("text", "progress update or explanation of the block"),
            (
                "blocked_on",
                "ids blocking progress; give [] for a progress report",
            ),
        ],
    ),
    (
        "tasks.form.revise_args",
        &[
            (
                "task",
                "task id to revise at its place; omit fields that should not change",
            ),
            ("line", "replacement one-line summary"),
            ("objective", OBJECTIVE),
            ("intent", INTENT),
            ("limits", LIMITS),
            ("read_first", READ_FIRST),
            ("done_means", DONE_MEANS),
            ("ask_when", ASK_WHEN),
            (
                "priority",
                "1 comes first in ready order; 0 clears priority",
            ),
            (
                "expected",
                "edit number you read; reject a revision if the task has changed",
            ),
            (
                "waits_on",
                "replacement list of prerequisite task ids; [] clears it",
            ),
            (
                "open_to_take",
                "whether the task is open for someone to take",
            ),
        ],
    ),
];

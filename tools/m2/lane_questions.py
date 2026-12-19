#!/usr/bin/env python3
"""lane_questions.py: THE LANE'S QUESTIONS PROJECTED FROM THE VAULT ONTO A PRIVATE COPY OF THE TABLE (row
record-and-project-lane-questions). Dormant: no step, no import and no landing runs it, and it never writes the lane's
table; tools/m2/check-vault-questions.sh checks it on a private copy of a q204-shaped table.

THE VAULT IS THE RECORD. A q-numbered question of the lane's table is a task there, as tools/m2/lane.sh import writes it
(its line the row's id, q204; its brief's objective the question; its limits "a question of the lane's table about
<row>: answered by the Owner, never taken"; its done means the default and the answer), asked, edited, answered in ONE act
of tasks.steer (AnswerLegacyQuestion, against the brief revision read) and reopened there. A genuine ask (tasks.ask) is
no row of the table: tasks.questions gives it, in the order of the asks' ids, and it is kept apart, never as a row.

Module API:
  project(db: sqlite3.Connection, rows: list[dict], questions: list[dict], events: list[dict]) -> None
      Creates tables (if absent) and projects legacy/build rows, genuine asks (in ascending ask-id order by rowid), and
      accepted-only events (unique by basis, replayed once) onto `db` inside a single savepoint/transaction. Unaccepted
      events (accepted is not True) are ignored so neither their basis nor their answer enters `db`. Any ambiguity stops
      with Stop and leaves `db` untouched.

CLI (on a private copy of a lane sqlite table):
  python3 -I tools/m2/lane_questions.py copy <table.sqlite> <copy.sqlite>
  python3 -I tools/m2/lane_questions.py project <copy.sqlite> <read.json>
  python3 -I tools/m2/lane_questions.py show <copy.sqlite>

Exit: 0 done; 1 refused (not a private copy, existing destination, unreadable/partial read);
3 stopped on an ambiguity, nothing written; 2 usage.
"""
import json
import os
import re
import sqlite3
import sys

QUESTION = re.compile(r"^a question of the lane's table about (.*): answered by the Owner, never taken$")
Q_LINE = re.compile(r"^q[0-9]+$")
ANSWERED = "answered: "
MARK = "lane_questions_copy"

_SCHEMA_ROWS = """
create table if not exists rows (
    id text primary key,
    kind text not null,
    position integer not null,
    state text not null,
    task text not null,
    piece text,
    question text,
    about text,
    default_meanwhile text,
    answer text,
    asked_by text,
    answered_by text,
    revision integer
);
"""

_SCHEMA_ASKS = """
create table if not exists asks (
    ask text primary key,
    question text not null,
    parent_task text,
    row_line text,
    asker text,
    asked_at integer,
    meanwhile text,
    state text,
    answer text,
    answered_by text
);
"""

_SCHEMA_EVENTS = """
create table if not exists events (
    basis text primary key,
    subject text not null,
    kind text not null,
    actor text,
    at integer,
    revision integer,
    detail text
);
"""

_COPY_EXTRA_ROW_COLS = (
    ("task", "text"),
    ("revision", "integer"),
    ("vault_order", "integer"),
    ("asked_by", "text"),
    ("asked_at", "integer"),
    ("answered_by", "text"),
    ("answered_at", "integer"),
)


class Refused(ValueError):
    """Not this tool's to write, or a read that is not whole (exit 1)."""


class Stop(ValueError):
    """An ambiguity: nothing is written (exit 3)."""


def _out(answer):
    return answer.get("output", answer) if isinstance(answer, dict) else answer


def _read_only(path: str) -> sqlite3.Connection:
    return sqlite3.connect("file:" + os.path.abspath(path) + "?mode=ro", uri=True)


def _tables(db: sqlite3.Connection) -> set[str]:
    return {row[0] for row in db.execute("select name from sqlite_master where type = 'table'")}


def _columns(db: sqlite3.Connection, table: str) -> set[str]:
    return {row[1] for row in db.execute(f"pragma table_info({table})")}


def _as_int_order(value, row_id: str) -> int:
    if isinstance(value, bool) or not isinstance(value, int):
        raise Stop(f"{row_id}: order must be an integer, got {value!r}")
    return int(value)


def _normalize_rows(rows: list[dict]) -> list[dict]:
    if not isinstance(rows, list):
        raise Stop("rows must be a list")
    normalized: list[dict] = []
    seen_ids: set[str] = set()
    seen_tasks: set[str] = set()
    for entry in rows:
        if not isinstance(entry, dict):
            raise Stop("each rows entry must be a dict")
        row_id = entry.get("id")
        if not isinstance(row_id, str) or not row_id:
            raise Stop(f"row missing string id: {entry!r}")
        if row_id in seen_ids:
            raise Stop(f"duplicate row id {row_id}")
        seen_ids.add(row_id)
        kind = entry.get("kind")
        if kind not in ("question", "build"):
            raise Stop(f"{row_id}: unknown row kind {kind!r}")
        raw_order = (
            entry["order"]
            if "order" in entry
            else entry.get("position", entry.get("priority"))
        )
        order = None if raw_order is None else _as_int_order(raw_order, row_id)
        task = entry.get("task") or ""
        if not isinstance(task, str):
            raise Stop(f"{row_id}: task must be a string")
        if task:
            if task in seen_tasks:
                raise Stop(f"duplicate task id {task}")
            seen_tasks.add(task)
        state = entry.get("state") or ""
        if kind == "question":
            default_val = (
                entry["default"]
                if "default" in entry
                else entry.get("default_meanwhile", entry.get("meanwhile", ""))
            )
            asked_by = (
                entry["asked_by"]
                if "asked_by" in entry
                else entry.get("asker", entry.get("author", ""))
            )
            answered_by = (
                entry["answered_by"]
                if "answered_by" in entry
                else entry.get("answerer", "")
            )
            normalized.append(
                {
                    "id": row_id,
                    "kind": "question",
                    "order": order,
                    "state": state,
                    "task": task,
                    "piece": None,
                    "question": entry.get("question", ""),
                    "about": entry.get("about", ""),
                    "default_meanwhile": default_val,
                    "answer": entry.get("answer", ""),
                    "asked_by": asked_by,
                    "asked_at": entry.get("asked_at"),
                    "answered_by": answered_by,
                    "answered_at": entry.get("answered_at"),
                    "revision": entry.get("revision"),
                }
            )
        else:
            normalized.append(
                {
                    "id": row_id,
                    "kind": "build",
                    "order": order,
                    "state": state,
                    "task": task,
                    "piece": entry.get("piece", ""),
                    "question": None,
                    "about": None,
                    "default_meanwhile": None,
                    "answer": None,
                    "asked_by": None,
                    "asked_at": None,
                    "answered_by": None,
                    "answered_at": None,
                    "revision": None,
                }
            )
    normalized.sort(key=lambda r: (r["order"] is None, r["order"] if r["order"] is not None else 0, r["id"]))
    return normalized


def _normalize_asks(questions: list[dict], row_tasks: set[str]) -> list[tuple]:
    if not isinstance(questions, list):
        raise Stop("questions must be a list")
    seen: dict[str, tuple] = {}
    for entry in questions:
        if not isinstance(entry, dict):
            raise Stop("each questions entry must be a dict")
        ask_id = entry["ask"] if "ask" in entry else entry.get("ask_id")
        if not isinstance(ask_id, str) or not ask_id:
            raise Stop(f"ask missing string id: {entry!r}")
        if ask_id in row_tasks:
            raise Stop(f"an ask of tasks.questions ({ask_id}) is a legacy question's task too")
        raw_answer = entry.get("answer")
        if isinstance(raw_answer, dict):
            ask_answer = raw_answer.get("text")
            ask_answered_by = raw_answer.get("by")
        else:
            ask_answer = raw_answer
            ask_answered_by = entry.get("answered_by")
        record = (
            ask_id,
            entry.get("question") or "",
            entry.get("row"),
            entry.get("row_line"),
            entry.get("asker"),
            entry.get("asked_at"),
            entry.get("meanwhile"),
            entry.get("state"),
            ask_answer,
            ask_answered_by,
        )
        if ask_id in seen:
            raise Stop(f"duplicate ask id {ask_id}")
        seen[ask_id] = record
    return [seen[ask_id] for ask_id in sorted(seen)]


def _normalize_events(events: list[dict]) -> list[tuple]:
    if not isinstance(events, list):
        raise Stop("events must be a list")
    accepted: dict[str, tuple] = {}
    for entry in events:
        if not isinstance(entry, dict):
            raise Stop("each events entry must be a dict")
        if entry.get("accepted") is not True:
            continue
        basis = entry.get("basis")
        if not isinstance(basis, str) or not basis:
            raise Stop(f"accepted event missing string basis: {entry!r}")
        detail = entry.get("answer") if "answer" in entry else entry.get("text")
        payload = (
            entry.get("id") or "",
            entry.get("kind") or "",
            entry.get("by"),
            entry.get("at"),
            entry.get("revision"),
            detail,
        )
        if basis in accepted:
            if accepted[basis] != payload:
                raise Stop(f"conflicting accepted events for basis {basis}")
            continue
        accepted[basis] = payload
    return [(basis, *payload) for basis, payload in accepted.items()]


def _check_existing(
    db: sqlite3.Connection,
    norm_rows: list[dict],
    norm_events: list[tuple],
) -> None:
    existing_tables = _tables(db)
    if "rows" in existing_tables:
        cols = _columns(db, "rows")
        required = {"id", "kind", "position", "state", "question", "about", "default_meanwhile", "answer"}
        if not required <= cols:
            raise Stop("the copy's table rows is not the lane's table")
        has_task = "task" in cols
        for r in norm_rows:
            if has_task:
                stood = db.execute("select kind, task from rows where id = ?", (r["id"],)).fetchone()
            else:
                row = db.execute("select kind from rows where id = ?", (r["id"],)).fetchone()
                stood = (row[0], None) if row else None
            if stood is None:
                continue
            if stood[0] != r["kind"]:
                raise Stop(f"the table's row {r['id']} is a {stood[0]} row; the vault's {r['id']} is a {r['kind']}")
            if stood[1] and r["task"] and stood[1] != r["task"]:
                raise Stop(
                    f"{r['id']} was the vault's task {stood[1]} at an earlier projection; this read's is {r['task']}"
                )
    if "events" in existing_tables:
        for ev in norm_events:
            said = db.execute(
                "select subject, kind, actor, at, revision, detail from events where basis = ?",
                (ev[0],),
            ).fetchone()
            if said is not None and tuple(said) != tuple(ev[1:]):
                raise Stop(f"the event {ev[0]} was recorded before as it does not read now")


def project(
    db: sqlite3.Connection,
    rows: list[dict],
    questions: list[dict],
    events: list[dict],
) -> dict[str, list[dict]] | list[dict] | None:
    """Project accepted vault rows, genuine asks (in ascending ask-id order), and accepted events onto `db`."""
    if not isinstance(db, sqlite3.Connection):
        raise Refused("db must be a sqlite3.Connection")
    norm_rows = _normalize_rows(rows)
    row_tasks = {r["task"] for r in norm_rows if r["task"]}
    norm_asks = _normalize_asks(questions, row_tasks)
    norm_events = _normalize_events(events)
    _check_existing(db, norm_rows, norm_events)

    was_in_tx = db.in_transaction
    db.execute("savepoint lane_questions_project")
    try:
        db.execute(_SCHEMA_ROWS)
        db.execute(_SCHEMA_ASKS)
        db.execute(_SCHEMA_EVENTS)
        cols = _columns(db, "rows")
        is_copy_schema = "vault_order" in cols

        for r in norm_rows:
            stood = db.execute("select 1 from rows where id = ?", (r["id"],)).fetchone()
            if r["kind"] == "question":
                if stood:
                    if is_copy_schema:
                        db.execute(
                            "update rows set state = ?, question = ?, about = ?, default_meanwhile = ?, answer = ?, "
                            "task = ?, revision = ?, vault_order = ?, asked_by = ?, asked_at = ?, "
                            "answered_by = ?, answered_at = ? where id = ?",
                            (
                                r["state"],
                                r["question"],
                                r["about"],
                                r["default_meanwhile"],
                                r["answer"],
                                r["task"],
                                r["revision"],
                                r["order"],
                                r["asked_by"],
                                r["asked_at"],
                                r["answered_by"],
                                r["answered_at"],
                                r["id"],
                            ),
                        )
                    else:
                        pos = r["order"] if r["order"] is not None else 0
                        db.execute(
                            "update rows set position = ?, state = ?, task = ?, piece = ?, question = ?, about = ?, "
                            "default_meanwhile = ?, answer = ?, asked_by = ?, answered_by = ?, revision = ? where id = ?",
                            (
                                pos,
                                r["state"],
                                r["task"],
                                None,
                                r["question"],
                                r["about"],
                                r["default_meanwhile"],
                                r["answer"],
                                r["asked_by"],
                                r["answered_by"],
                                r["revision"],
                                r["id"],
                            ),
                        )
                else:
                    if is_copy_schema:
                        pos = (
                            r["order"]
                            if r["order"] is not None
                            else int(db.execute("select coalesce(max(position), 0) + 1 from rows").fetchone()[0])
                        )
                        db.execute(
                            "insert into rows (id, kind, position, state, question, about, default_meanwhile, answer, "
                            "task, revision, vault_order, asked_by, asked_at, answered_by, answered_at) "
                            "values (?, 'question', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                            (
                                r["id"],
                                pos,
                                r["state"],
                                r["question"],
                                r["about"],
                                r["default_meanwhile"],
                                r["answer"],
                                r["task"],
                                r["revision"],
                                r["order"],
                                r["asked_by"],
                                r["asked_at"],
                                r["answered_by"],
                                r["answered_at"],
                            ),
                        )
                    else:
                        pos = (
                            r["order"]
                            if r["order"] is not None
                            else int(db.execute("select coalesce(max(position), 0) + 1 from rows").fetchone()[0])
                        )
                        db.execute(
                            "insert into rows (id, kind, position, state, task, piece, question, about, "
                            "default_meanwhile, answer, asked_by, answered_by, revision) "
                            "values (?, 'question', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                            (
                                r["id"],
                                pos,
                                r["state"],
                                r["task"],
                                None,
                                r["question"],
                                r["about"],
                                r["default_meanwhile"],
                                r["answer"],
                                r["asked_by"],
                                r["answered_by"],
                                r["revision"],
                            ),
                        )
            else:
                pos = (
                    r["order"]
                    if r["order"] is not None
                    else int(db.execute("select coalesce(max(position), 0) + 1 from rows").fetchone()[0])
                )
                if stood:
                    if is_copy_schema:
                        db.execute(
                            "update rows set state = ?, task = ?, piece = ?, vault_order = ? where id = ?",
                            (r["state"], r["task"], r["piece"], r["order"], r["id"]),
                        )
                    else:
                        db.execute(
                            "update rows set position = ?, state = ?, task = ?, piece = ? where id = ?",
                            (pos, r["state"], r["task"], r["piece"], r["id"]),
                        )
                else:
                    if is_copy_schema:
                        db.execute(
                            "insert into rows (id, kind, position, state, task, piece, vault_order) "
                            "values (?, 'build', ?, ?, ?, ?, ?)",
                            (r["id"], pos, r["state"], r["task"], r["piece"], r["order"]),
                        )
                    else:
                        db.execute(
                            "insert into rows (id, kind, position, state, task, piece) "
                            "values (?, 'build', ?, ?, ?, ?)",
                            (r["id"], pos, r["state"], r["task"], r["piece"]),
                        )

        existing_asks = db.execute(
            "select ask, question, parent_task, row_line, asker, asked_at, meanwhile, state, answer, answered_by "
            "from asks order by rowid"
        ).fetchall()
        if existing_asks != norm_asks:
            db.execute("delete from asks")
            db.executemany(
                "insert into asks (ask, question, parent_task, row_line, asker, asked_at, meanwhile, state, answer, answered_by) "
                "values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                norm_asks,
            )

        for ev in norm_events:
            db.execute(
                "insert or ignore into events (basis, subject, kind, actor, at, revision, detail) "
                "values (?, ?, ?, ?, ?, ?, ?)",
                ev,
            )
    except BaseException:
        db.execute("rollback to savepoint lane_questions_project")
        db.execute("release savepoint lane_questions_project")
        raise
    else:
        db.execute("release savepoint lane_questions_project")
        if not was_in_tx and db.in_transaction:
            db.commit()
    return None


def _copy(table: str, dest: str) -> str:
    if os.path.lexists(dest):
        raise Refused(f"{dest} stands already: a copy is made into a new file only")
    if not os.path.isfile(table):
        raise Refused(f"{table} is no table file")
    src = _read_only(table)
    try:
        if not src.execute("select 1 from sqlite_master where type = 'table' and name = 'rows'").fetchone():
            raise Refused(f"{table} holds no table rows")
        dst = sqlite3.connect(dest, isolation_level=None)
        try:
            src.backup(dst)
            cols = _columns(dst, "rows")
            for name, col_type in _COPY_EXTRA_ROW_COLS:
                if name not in cols:
                    dst.execute(f"alter table rows add column {name} {col_type}")
            dst.executescript(f"create table {MARK} (source text not null);" + _SCHEMA_ASKS + _SCHEMA_EVENTS)
            dst.execute(f"insert into {MARK} values (?)", (os.path.realpath(table),))
        except BaseException:
            dst.close()
            if os.path.lexists(dest):
                os.unlink(dest)
            raise
        dst.close()
    finally:
        src.close()
    return f"the private copy {dest} of {table}, which is never written here"


def _private(path: str) -> str:
    """The copy's file, when `copy` made it; anything else (the lane's table) is refused before it is opened to write."""
    if not os.path.isfile(path):
        raise Refused(f"{path} is no file")
    db = _read_only(path)
    try:
        marked = db.execute("select 1 from sqlite_master where type = 'table' and name = ?", (MARK,)).fetchone()
        source = db.execute(f"select source from {MARK}").fetchone() if marked else None
    finally:
        db.close()
    if not source or source[0] == os.path.realpath(path):
        raise Refused(f"{path} is no private copy made by `copy`: the lane's table is never written here")
    return path


def _question_from_vault(task: dict, brief_seen: dict, history: dict, about: str) -> tuple[dict, list[dict]]:
    """One legacy question as the vault holds it, and its accepted events, each with what it said when written."""
    line, brief = task["line"], brief_seen.get("brief") or {}
    means = brief.get("done_means") or []
    if len(means) != 2:
        raise Stop(f"{line}: its done means are not a default and an answer ({len(means)} of them)")
    results = sorted(history.get("results") or [], key=lambda r: (r.get("at") or 0, r.get("result") or ""))
    closing = [r for r in results if r.get("closes")]
    done = task.get("state") == "Done"
    if len(closing) > 1 or done != bool(closing):
        raise Stop(f"{line}: it reads {task.get('state')} with {len(closing)} closing result(s)")
    if closing and closing[0].get("text") != ANSWERED + means[1]:
        raise Stop(f"{line}: its closing result does not say the answer its brief holds")
    answers = [r for r in results if (r.get("text") or "").startswith(ANSWERED)]
    last = answers[-1] if answers else {}
    ev_list = [
        {
            "basis": "asked:" + task["task"],
            "id": line,
            "kind": "asked",
            "by": history.get("made_by"),
            "at": history.get("made_at"),
            "accepted": True,
        },
        {
            "basis": f"revision:{task['task']}:{brief_seen.get('newest')}",
            "id": line,
            "kind": "revised",
            "by": None,
            "at": None,
            "revision": brief_seen.get("newest"),
            "answer": means[1],
            "accepted": True,
        },
    ]
    for r in results:
        ev_list.append(
            {
                "basis": "result:" + r["result"],
                "id": line,
                "kind": "answered",
                "by": r.get("by"),
                "at": r.get("at"),
                "answer": r.get("text"),
                "accepted": True,
            }
        )
        aside = r.get("set_aside")
        if aside:
            ev_list.append(
                {
                    "basis": "set_aside:" + r["result"],
                    "id": line,
                    "kind": "reopened",
                    "by": aside.get("by"),
                    "at": aside.get("at"),
                    "answer": aside.get("why"),
                    "accepted": True,
                }
            )
    row = {
        "id": line,
        "kind": "question",
        "task": task["task"],
        "state": "answered" if done else "open",
        "question": brief.get("objective") or "",
        "about": about,
        "default": means[0],
        "answer": means[1],
        "revision": brief_seen.get("newest"),
        "order": brief_seen.get("priority"),
        "asked_by": history.get("made_by"),
        "asked_at": history.get("made_at"),
        "answered_by": last.get("by"),
        "answered_at": last.get("at"),
    }
    return row, ev_list


def _from_vault_read(read: dict) -> tuple[list[dict], list[dict], list[dict]]:
    pages = [_out(page) for page in read.get("lists") or []]
    if not pages:
        raise Refused("the read holds no answer of tasks.list")
    if sum(int(page.get("unreadable") or 0) for page in pages):
        raise Refused("the door could not read every row at the table's place: the read is not whole")
    briefs = {task: _out(seen) for task, seen in (read.get("briefs") or {}).items()}
    tries = {task: _out(seen) for task, seen in (read.get("tries") or {}).items()}
    rows_out: list[dict] = []
    events_out: list[dict] = []
    by_line: dict[str, str] = {}
    for _, task in (pair for page in pages for pair in page.get("tasks") or []):
        if task.get("role") in ("Ask", "Checkin"):
            continue
        brief = (briefs.get(task["task"]) or {}).get("brief") or {}
        about = [m.group(1) for m in map(QUESTION.match, brief.get("limits") or []) if m]
        numbered = bool(Q_LINE.match(task.get("line") or ""))
        if not about and not numbered:
            continue
        if task["task"] not in briefs or task["task"] not in tries:
            raise Refused(f"the read gives no brief or no tries of the question {task.get('line')}")
        if not numbered or len(about) != 1:
            raise Stop(
                f"{task.get('line')!r}: a question by half (q-numbered: {numbered}; marks of a question: {len(about)})"
            )
        if task["line"] in by_line:
            raise Stop(f"two tasks are the question {task['line']}: {by_line[task['line']]} and {task['task']}")
        by_line[task["line"]] = task["task"]
        row, evs = _question_from_vault(task, briefs[task["task"]], tries[task["task"]], about[0])
        rows_out.append(row)
        events_out.extend(evs)
    asks = (_out(read.get("questions") or {}) or {}).get("questions") or []
    ids = [ask.get("ask") for ask in asks]
    if not all(isinstance(ask, str) for ask in ids) or ids != sorted(set(ids)):
        raise Stop("tasks.questions did not give the asks once each, in the order of their ids")
    if set(ids) & {q["task"] for q in rows_out}:
        raise Stop("an ask of tasks.questions is a legacy question's task too")
    return rows_out, asks, events_out


def _project_file(path: str, read_path: str) -> str:
    _private(path)
    try:
        with open(read_path, encoding="utf-8") as fh:
            read = json.load(fh)
    except (OSError, ValueError) as why:
        raise Refused(f"the read {read_path} does not read as JSON: {why}") from None
    try:
        rows_out, asks_out, events_out = _from_vault_read(read)
    except (Refused, Stop):
        raise
    except (AttributeError, KeyError, TypeError, ValueError) as why:
        raise Refused(f"the read {read_path} is not in the door's form: {why!r}") from None
    db = sqlite3.connect(path, isolation_level=None)
    try:
        db.execute("begin immediate")
        try:
            before = db.execute("select count(*) from events").fetchone()[0]
            project(db, rows_out, asks_out, events_out)
            after = db.execute("select count(*) from events").fetchone()[0]
        except BaseException:
            db.execute("rollback")
            raise
        db.execute("commit")
    finally:
        db.close()
    new = after - before
    answered = sum(q["state"] == "answered" for q in rows_out)
    return (
        f"{len(rows_out)} legacy question(s) projected onto {path} ({answered} answered), {new} new event(s) "
        f"recorded once, {len(asks_out)} ask(s) kept apart in the order of their ids"
    )


def _show(path: str):
    db = _read_only(_private(path))
    db.row_factory = sqlite3.Row
    try:
        rows = lambda sql: [dict(row) for row in db.execute(sql)]
        print(
            json.dumps(
                {
                    "questions": rows(
                        "select id, state, position, question, about, default_meanwhile, answer, task, "
                        "revision, vault_order, asked_by as asker, asked_at, answered_by, answered_at "
                        "from rows where kind = 'question' order by position, id"
                    ),
                    "asks": rows(
                        "select rowid as position, ask, parent_task as row, row_line, question, asker, "
                        "asked_at, meanwhile, state, answer, answered_by from asks order by rowid"
                    ),
                    "events": rows(
                        "select rowid as n, basis as event, subject as row, kind, actor as by, at, revision, "
                        "detail as text from events order by rowid"
                    ),
                    "kinds": rows("select kind, count(*) as rows from rows group by kind order by kind"),
                },
                sort_keys=True,
            )
        )
    finally:
        db.close()
    return None


def _main(argv: list[str]) -> int:
    verbs = {"copy": (_copy, 2), "project": (_project_file, 2), "show": (_show, 1)}
    if len(argv) < 2 or argv[1] not in verbs or len(argv) != 2 + verbs[argv[1]][1]:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    try:
        said = verbs[argv[1]][0](*argv[2:])
    except Refused as why:
        print(f"lane questions refused: {why}")
        return 1
    except Stop as why:
        print(f"lane questions stopped, nothing written: {why}")
        return 3
    if said:
        print(f"lane questions: {said}")
    return 0


if __name__ == "__main__":
    sys.exit(_main(sys.argv))

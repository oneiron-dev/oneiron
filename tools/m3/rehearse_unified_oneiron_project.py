#!/usr/bin/env python3
"""Rehearsal: a vault's scattered Oneiron projects become ONE project with five rooms, a Corpus and a bound repo.

It runs on a scratch vault it makes itself and throws away, never on a vault that is in use:

  1. A scratch vault is made and given the fragmented state a real vault has today: five separate projects
     (Oneiron Engine, Oneiron App, Oneiron Docs, Oneiron UI Design, Oneiron Releases), each with a note and a task.
  2. BEFORE anything is changed, while the vault is LIVE, `oneiron host backup` writes an image and the key folder
     is copied. That pair is the way back.
  3. ONE project `Oneiron` is proposed, framed and started. Five rooms (engine, app, docs, design, releases) are
     made, each at its own sub-place of the project's place (`relationship: One(<id>)`), and linked to the project.
  4. A Corpus is attached at the project's place: two `import.source.attach` sources fed by `import.folder.delta`
     (the memory mirror's folder and the delta ingest's folder, here two fixture folders), with every file named by its
     path INSIDE its folder. The repo `oneiron` is bound to the project by name (no path of a machine).
     Every room gets a note and a task.
  5. V1..V8 are checked: rooms visible at distinct places; one project; notes and tasks readable in every room;
     the corpus searchable by chunk; the repo bound with no host path anywhere; the whole migration run AGAIN
     changes no row of any table; and Drill A, the true rollback: the image restored into a fresh folder is the
     vault as it was before the migration, table by table, with everything that was scheduled still scheduled; and
     once the Owner says that no other machine is left, a scheduled job fires there.

Use: python3 -I tools/m3/rehearse_unified_oneiron_project.py --oneiron <built oneiron> [--scratch-parent /tmp] [--keep]
[--never-under <folder>[,<folder>...]]... (or M1_PROGRAM=<built oneiron>, ONEIRON_REHEARSAL_NEVER_UNDER=<folder>,...).
It builds nothing. It prints what it does, a JSON report, and on success the line
`unified oneiron project rehearsal green`.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import socket
import stat
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(ROOT / "kits" / "resident"))
import address  # noqa: E402  (the resident kit's Place reader: one canonical JSON for a place)

GREEN = "unified oneiron project rehearsal green"
LEGACY = ["Oneiron Engine", "Oneiron App", "Oneiron Docs", "Oneiron UI Design", "Oneiron Releases"]
UNIFIED = "Oneiron"
ROOMS = ["engine", "app", "docs", "design", "releases"]
REPO_NAME = "oneiron"
PACKS = ["notes", "talk", "tasks", "import"]
VERBS = {
    "notes.create", "notes.list", "notes.brief.view", "tasks.create", "tasks.get", "tasks.list",
    "import.source.attach", "import.folder.delta", "import.read", "import.search", "import.repo.bind",
    "import.repo.list",
}
# Folders the scratch vault is never made under, where the caller names any: beside each `--never-under`.
NEVER_UNDER_ENV = "ONEIRON_REHEARSAL_NEVER_UNDER"
CHUNK_MAX_BYTES = 8192
# The Gate's own record that calls were made: every call leaves its receipt, its measure and its nonce, also one
# that changes nothing (a delta of a folder that stands as it is, a task that stood already, a read). A second run
# of the migration makes calls, so these tables grow. Every OTHER table must stay as it was, row for row.
CALL_LEDGER = {"gate.call", "gate.measurement", "gate.receipt", "gate.receipt_line_here", "gate.receipt_signature",
               "gate.run_measure", "grant.nonce"}
# What a machine keeps of its OWN running, which an image does not carry to the folder it is restored into (or
# which the restore and the first turns after it write anew): the Gate's calls, receipts and measures on that
# machine (a restore is itself receipted), the machine's row, its runs and what it has scheduled, the restore's
# marks, and the order index that turns make again. A rollback is judged on every OTHER table: what people and
# packs wrote. The report names each of these tables that differed, with its rows before and after.
MACHINE_RUN_STATE = CALL_LEDGER | {
    "gate.local", "gate.run_measure_index", "machine.machine", "run.journal", "run.try", "schedule.due",
    "schedule.due_index", "replica.brought_back", "replica.copy_state", "store.copy", "memory.index.order",
    "memory.index.order.row",
}
# What the packs of this vault schedule, one due row and one index entry each. A restore moves a repeating job's next
# time past the restore, so the rows are counted here and their digests are not compared.
SCHEDULED = ["import.rescan", "notes.age", "notes.tombstone.review"]
RESCAN_EVERY = "import.rescan.every"     # the cadence of `import.rescan`: 300 000 ms until it is set
RESCAN_FAST_MS = 2000
# Tables that hold what was written. They must be among the ones compared, or the comparison proves nothing.
WRITTEN = {"memory.entity", "project.revision", "vault.act", "gate.receipt_line"}


class Red(Exception):
    """A check that did not hold."""


def need(condition, why: str, *shown) -> None:
    if not condition:
        detail = "; ".join(json.dumps(item, default=str)[:1200] for item in shown)
        raise Red(f"{why}{': ' + detail if detail else ''}")


def say(text: str) -> None:
    print(text, flush=True)


# --------------------------------------------------------------------------------------------------------------
# One scratch vault: its folders, its door, its calls.

class Vault:
    def __init__(self, oneiron: str, work: Path, data: Path, keys: Path, name: str):
        self.oneiron, self.work, self.data, self.keys, self.name = oneiron, work, data, keys, name
        self.owner_sock = keys / "door"
        self.seats_sock = work / f"{name}.seats.sock"
        self.log = work / f"{name}.door.log"
        self.door: subprocess.Popen | None = None

    def env(self, door: bool = True) -> dict[str, str]:
        env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin")}
        if door:
            env["ONEIRON_DOOR"] = str(self.owner_sock)
        return env

    def program(self, args: list[str], *, stdin: str | None = None, door: bool = True, timeout: int = 180):
        return subprocess.run(
            [self.oneiron, *args], input=stdin, cwd=self.work, env=self.env(door), capture_output=True, text=True,
            timeout=timeout, check=False,
        )

    def make(self) -> None:
        made = self.program(
            ["make", str(self.data), str(self.keys), "--first-person", "Owner", "--recovery-kit",
             str(self.work / f"{self.name}.kit.txt")],
            door=False,
        )
        need(made.returncode == 0 and "made vault " in made.stdout + made.stderr, "the scratch vault was not made",
             made.stdout[-400:], made.stderr[-400:])

    def start(self) -> dict:
        need(self.door is None, "the door of this vault runs already")
        with open(self.log, "ab") as log:
            self.door = subprocess.Popen(
                [self.oneiron, "run", str(self.data), str(self.keys), "--seats", str(self.seats_sock)],
                cwd=self.work, env=self.env(door=False), stdin=subprocess.DEVNULL, stdout=log, stderr=log,
            )
        for _ in range(240):
            if self.owner_sock.is_socket():
                status = self.program(["status"], timeout=15)
                if status.returncode == 0 and status.stdout.strip():
                    return json.loads(status.stdout)
            if self.door.poll() is not None:
                break
            time.sleep(0.25)
        tail = self.log.read_text(errors="replace")[-600:] if self.log.exists() else ""
        raise Red(f"the door of the {self.name} vault did not come up: {tail}")

    def stop(self) -> None:
        if self.door is None:
            return
        door, self.door = self.door, None
        said = self.program(["stop"], timeout=30)
        try:
            code = door.wait(timeout=60)
        except subprocess.TimeoutExpired:
            door.kill()
            door.wait()
            raise Red(f"the door of the {self.name} vault did not close") from None
        need(said.returncode == 0 and code == 0, f"the {self.name} vault did not stop clean", said.stdout[-300:], code)

    def kill(self) -> None:
        if self.door is not None and self.door.poll() is None:
            self.program(["stop"], timeout=15)
            try:
                self.door.wait(timeout=20)
            except subprocess.TimeoutExpired:
                self.door.kill()
                self.door.wait()
        self.door = None

    def cli(self, args: list[str], *, stdin: str | None = None) -> dict:
        ran = self.program(args, stdin=stdin)
        need(ran.returncode == 0, f"`oneiron {' '.join(args[:3])}` failed", ran.stdout[-600:], ran.stderr[-600:])
        return json.loads(ran.stdout) if ran.stdout.strip() else {}

    def _call(self, verb: str, args, place, args_raw, call_name):
        cmd = ["call", verb]
        if place is not None:
            cmd += ["--place", address.canonical_place_json(place)]
        if call_name is not None:
            cmd += ["--call", call_name]
        stdin = None
        if args_raw is not None:
            cmd += ["--args-raw", args_raw]
        else:
            cmd.append("--args-stdin")
            stdin = json.dumps(args, separators=(",", ":"), ensure_ascii=False)
        ran = self.program(cmd, stdin=stdin)
        try:
            said = json.loads(ran.stdout) if ran.stdout.strip() else {}
        except json.JSONDecodeError:
            said = {"unreadable": ran.stdout[-400:]}
        return ran, said

    def call(self, verb: str, args=None, *, place=None, args_raw=None, call_name=None):
        """The verb, done: its output."""
        ran, said = self._call(verb, args, place, args_raw, call_name)
        need(ran.returncode == 0 and said.get("answer") == "done", f"{verb} was not done", said, ran.stderr[-400:])
        return said["output"]

    def refused(self, verb: str, args=None, *, place=None) -> str:
        """The verb, refused: the word it was refused with."""
        ran, said = self._call(verb, args, place, None, None)
        need(ran.returncode != 0, f"{verb} was done, and a refusal was due", said)
        word = (said.get("data") or {}).get("word")
        need(isinstance(word, str), f"{verb} failed with no word of refusal", said, ran.stderr[-400:])
        return word

    def whole_count(self) -> dict:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
            sock.settimeout(120)
            sock.connect(str(self.owner_sock))
            sock.sendall(b'{"jsonrpc":"2.0","id":1,"method":"whole_count","params":{}}\n')
            with sock.makefile("rb") as answer:
                reply = json.loads(answer.readline())
        need("result" in reply, "whole_count did not answer", reply.get("error"))
        count = reply["result"]
        need(count.get("whole") and not count.get("unread"), "the vault could not be counted whole",
             {k: count.get(k) for k in ("whole", "unread")})
        return count

    def settled(self) -> dict:
        """The count once the vault stands still: two counts in a row at one commit, with no work owed between."""
        last = None
        for _ in range(240):
            count = self.whole_count()
            mark = (count.get("commit"), count.get("commit_at_end", count.get("commit")))
            if last is not None and mark == last and mark[0] == mark[1]:
                return count
            last = mark
            time.sleep(0.5)
        raise Red(f"the {self.name} vault never stood still (last commit {last})")


def tables_of(count: dict) -> dict[str, tuple[int, str | None]]:
    return {row["table"]: (row["rows"], row.get("digest")) for row in count["tables"]}


def rows_in(count: dict, table: str) -> int:
    return tables_of(count).get(table, (0, None))[0]


def scheduled(count: dict) -> dict[str, int]:
    return {"schedule.due": rows_in(count, "schedule.due"), "schedule.due_index": rows_in(count, "schedule.due_index")}


def table_drift(before: dict, after: dict) -> dict[str, list]:
    a, b = tables_of(before), tables_of(after)
    return {name: [a.get(name), b.get(name)] for name in sorted(set(a) | set(b)) if a.get(name) != b.get(name)}


# --------------------------------------------------------------------------------------------------------------
# Fixtures: the two folders a host mirrors into the Corpus.

MARK_CHUNK = "quillfeather lantern"      # in ONE late section of a long page: found only through its chunk
MARK_RULES = "saltmarsh heron"           # in a page whose kind is not cut into chunks: found as a whole document
MARK_LONG = "cobaltine ferryman"         # in the last paragraph of a page longer than 480 000 bytes
MARK_GONE = "thistledown ledger"         # in a page that leaves its folder: kept readable (the rule set's Keep)
MARK_OLD = "gullwing almanac"            # in the first version of a page that is edited: found no more
MARK_EDIT = "harborlight census"         # in its second version


def memory_mirror_fixture(folder: Path) -> None:
    folder.mkdir(parents=True)
    sections = []
    for n in range(1, 41):
        body = (f"Rollback drill {n}: the image is written while the vault is live, then restored into a fresh "
                f"folder and counted table by table against the count taken before the move. ") * 9
        if n == 33:
            body += f"The night watch calls this step the {MARK_CHUNK}. "
        sections.append(f"## Drill {n}\n\n{body.strip()}\n")
    pages = {
        "MEMORY.md": "# Memory index\n\n- [Engine hub](hub-engine.md)\n- [House hub](hub-house.md)\n",
        "hub-engine.md": "---\ntype: hub\ntitle: Engine hub\n---\n- [Chunk ceiling](fact-chunk-ceiling.md)\n"
                         "- [Rollback lesson](lesson-rollback.md#drill-33)\n- [Old dashboard](pointer-old-dash.md)\n",
        "hub-house.md": "---\ntype: hub\ntitle: House hub\n---\n- [No raw paths](owner-ruling-no-paths.md)\n"
                        "- [Restore rules](HOW-TO-restore.md)\n- [Scratch](scratch-note.md)\n",
        "fact-chunk-ceiling.md": "---\ntype: fact\ntitle: Chunk ceiling\ntags: [corpus, chunks]\n---\n"
                                 f"A corpus chunk holds at most 8192 bytes. First measured in the {MARK_OLD}.\n",
        "lesson-rollback.md": "---\ntype: lesson\ntitle: Rollback lesson\n---\n# Rollback lesson\n\n" + "\n".join(sections),
        "owner-ruling-no-paths.md": "---\ntype: owner-ruling\ntitle: No raw paths\n---\n"
                                    "A vault row never holds a path of a machine. A repo is bound by its name.\n",
        "pointer-old-dash.md": "---\ntype: pointer\ntitle: Old dashboard\n---\nThe old dashboard moved to the design room.\n",
        "HOW-TO-restore.md": f"# How to restore\n\nStop every holder, restore into an empty folder, count. "
                             f"The {MARK_RULES} rule: never restore over a vault in use.\n",
        "scratch-note.md": f"---\ntype: reference\ntitle: Scratch\n---\nA page that will leave the folder: {MARK_GONE}.\n",
    }
    for name, text in pages.items():
        (folder / name).write_text(text, encoding="utf-8")


def delta_ingest_fixture(folder: Path) -> None:
    folder.mkdir(parents=True)
    line = "The kernel of the transfer operator is spanned by the constant modes of the lattice.\n\n"
    long_page = "# Long lattice study\n\n" + line * 6400 + f"Last line: the {MARK_LONG} closes the study.\n"
    need(len(long_page.encode()) > 480_000, "the long fixture page is not past 480 000 bytes")
    pages = {
        "S042-benchmark-drift-report-v1.md": "# Benchmark drift\n\nA study of the benchmark's drift and what the storage layer says.\n",
        "S051-grant-landscape-report-v1.md": "# Grant landscape\n\nWhich public funds take applications this spring.\n",
        "S077-long-lattice-study-report-v1.md": long_page,
        "journal-compaction-notes.md": "# Journal compaction\n\nThe oneiron engine compacts the vault journal in the background.\n",
        "freelance-leads-january.txt": "Freelance leads for January: two translation jobs and one audit.\n",
        "B-20270101-RECORD.json": json.dumps({"stage": "seed", "subject": "tidal locking", "score": 7}),
        "research-brief-compiler-hits-DRAFT-001.md": "# Compiler hits\n\nDraft 1: three compiler papers.\n",
        "research-brief-compiler-hits-DRAFT-003.md": "# Compiler hits\n\nDraft 3: five compiler papers, two new.\n",
    }
    for name, text in pages.items():
        (folder / name).write_text(text, encoding="utf-8")


LINK = re.compile(r"\]\(([^)\s]+?\.md)(?:#[^)]*)?\)")
DRAFT = re.compile(r"^(research-brief-.+-hits-DRAFT-)(\d+)(\.md)$")


def folder_delta(folder: Path, extensions: set[str], sent: dict[str, dict], *, hubs: bool, source: str) -> tuple[dict, dict]:
    """What a host sends for one folder: the files that changed whole, the others by name and hash, what is gone.

    Every file is named by its path INSIDE the folder. `sent` is what the vault was last told (id -> hash, tags).
    """
    found: dict[str, bytes] = {}
    for path in sorted(folder.rglob("*")):
        if path.is_file() and not path.is_symlink() and path.suffix.lstrip(".").lower() in extensions:
            found[path.relative_to(folder).as_posix()] = path.read_bytes()
    tags: dict[str, list[str]] = {name: [] for name in found}
    if hubs:
        # The hub a page hangs under: the first hub or index page, in the order of their names, that links it.
        for name, data in found.items():
            text = data.decode("utf-8", "replace")
            if name == "MEMORY.md" or re.search(r"^type:\s*hub\s*$", text, re.M):
                for target in LINK.findall(text):
                    if target in found and target != name and not tags[target]:
                        tags[target] = [f"hub:{Path(name).stem}"]
    # Of the rolling drafts of one page, the highest in the folder is the page.
    top: dict[str, int] = {}
    for name in found:
        if (m := DRAFT.match(name)):
            top[m.group(1)] = max(top.get(m.group(1), 0), int(m.group(2)))
    items, now = [], {}
    for name, data in found.items():
        m = DRAFT.match(name)
        if m and int(m.group(2)) != top[m.group(1)]:
            continue
        digest = hashlib.sha256(data).digest()
        same = sent.get(name) == {"sha256": digest.hex(), "tags": tags[name]}
        items.append({
            "id": name, "sha256": list(digest), "bytes": [] if same else list(data),
            "mtime_ms": int((folder / name).stat().st_mtime * 1000), "tags": tags[name],
        })
        now[name] = {"sha256": digest.hex(), "tags": tags[name]}
    deleted = sorted(name for name in sent if name not in now)
    return {"source": source, "items": items, "deleted": deleted, "complete": True}, now


# --------------------------------------------------------------------------------------------------------------
# The steps.

def note_args(title: str, text: str) -> dict:
    return {
        "kind": "observation", "title": title, "text": text, "tags": [], "about": [],
        "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
        "source": "UserStated", "written_from": [], "origin": None,
    }


def task_args(line: str, objective: str, key: str) -> dict:
    return {
        "line": line, "role": "Task",
        "brief": {"objective": objective, "intent": "", "limits": [], "read_first": [], "done_means": ["true", ""],
                  "ask_when": []},
        "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": True,
        "watch": False, "origin": None, "written_from": [],
        "caller_key": list(hashlib.sha256(key.encode()).digest()), "reviewer": None, "accept_after_ms": None,
        "short_name": None, "expected": None,
    }


TASK_QUERY = {"asked": None, "origin": None, "role": None, "live_only": False, "count": 0, "after": None,
              "ready_only": False, "cut": False, "stamp_only": False, "newest_first": False}


def tasks_at(vault: Vault, place: dict) -> set[str]:
    query, ids = dict(TASK_QUERY), set()
    while True:
        page = vault.call("tasks.list", query, place=place)
        need(not page["unreadable"], "a task of the list could not be read", page["unreadable"])
        ids.update(row["task"] for _, row in page["tasks"])
        if not page["more"]:
            return ids
        query["after"] = page["next"]


def notes_at(vault: Vault, place: dict) -> dict[str, str]:
    listed = vault.call("notes.list", {"kind": None, "tag": None, "about": None, "count": None}, place=place)
    return {row["title"]: row["note"] for row in listed}


def new_agent(vault: Vault, label: str, machine: str) -> str:
    invited = vault.call("people.invite", {"kind": "Agent", "label": label, "lasts": 86_400_000, "by_link": False,
                                           "asks_account": False})
    vault.call("people.accept", {"invitation": invited["invitation"]})
    vault.call("machine.name_agent", {"agent": invited["person"], "machine": machine, "moved_from": None})
    return invited["person"]


def projects_named(vault: Vault, root_id: str) -> dict[str, list[str]]:
    """The projects under the vault's root, by name."""
    named: dict[str, list[str]] = {}
    for child in vault.call("project.read_children", root_id):
        project = child["project"] if isinstance(child, dict) else child
        seen = vault.call("project.read", project)
        named.setdefault(seen["name"], []).append(project)
    return named


def start_project(vault: Vault, ids: dict, name: str, label: str) -> dict:
    lead = new_agent(vault, label, ids["machine"])
    proposal = {"shown_to": ids["owner"], "card": {
        "name": name, "goal": None, "lead": lead, "board": [ids["owner"]], "members": [lead],
        "parents": [ids["root"]], "world": ids["world"], "slice": {"places": None, "powers": None}}}
    card = vault.call("project.propose", proposal)
    frame = vault.cli(["project-frame", json.dumps({"card": card})])
    place = address.normalize_place(frame["place"])
    started = vault.call("project.start", args_raw=frame["args_raw"])
    need(started["project"] == frame["project"] == place["project"]["One"], "the project started is not the framed one",
         started, frame["project"])
    need(vault.call("project.read", started["project"])["home_room"] == started["home_room"],
         "the project's home room is not the one its start named")
    return {"project": started["project"], "home_room": started["home_room"], "place": place, "lead": lead}


def link_and_seat(vault: Vault, at: dict, room: str, project: str, who: str, *, linked_at: dict | None = None) -> None:
    """The room linked to its project (an act AT THE PROJECT'S PLACE), and the project's lead seated in it."""
    linked = vault.call("scope.link_room_project", {"room": room, "project": project}, place=linked_at or at)
    need((linked["room"], linked["project"]) == (room, project), "the room was not linked to the project", linked)
    roster = vault.call("scope.read_roster", {"of": room, "within": {"from": None, "until": None}, "labels": False},
                        place=at)
    if not any(m["who"] == who and m.get("in_now", True) for m in roster["members"]):
        vault.call("scope.add_to_room", {"room": room, "who": who, "history": "Full", "role": None}, place=at)


def seed_fragmented(vault: Vault, ids: dict) -> dict:
    """The state before: five separate projects, each with a note and a task at its own place."""
    seeded = {}
    for n, name in enumerate(LEGACY):
        slug = name.lower().replace(" ", "-")
        made = start_project(vault, ids, name, f"{slug}-lead")
        link_and_seat(vault, made["place"], made["home_room"], made["project"], made["lead"])
        note = vault.call("notes.create", note_args(f"{name} bulletin", f"Kept in the old project {name}."),
                          place=made["place"])["note"]
        task = vault.call("tasks.create", task_args(f"w-00{n + 1:02d}", f"close the old backlog of {name}",
                                                    f"legacy/{slug}"), place=made["place"])["task"]
        seeded[name] = {**made, "note": note, "task": task}
        say(f"  seeded the separate project {name!r} ({made['project'][:12]}) with a note and a task")
    return seeded


def check_fragmented(vault: Vault, ids: dict, seeded: dict) -> dict:
    named = projects_named(vault, ids["root"])
    for name, was in seeded.items():
        need(named.get(name) == [was["project"]], f"the old project {name} is not there as it was", named.get(name))
        need(was["note"] in notes_at(vault, was["place"]).values(), f"the note of {name} is not readable")
        need(vault.call("tasks.get", {"task": was["task"]}, place=was["place"])["task"] == was["task"],
             f"the task of {name} is not readable")
    return named


def room_place(project_place: dict, name: str) -> dict:
    # The room's own sub-place of the project's place. Its id is made from the room's name alone, so that a second
    # run of the migration names the same place.
    rel = "01" + hashlib.sha256(f"unified-oneiron/room/{name}".encode()).hexdigest()
    return address.normalize_place({**project_place, "relationship": {"One": rel}})


def save_manifest(file: Path, manifest: dict) -> None:
    """The manifest whole or as it was before: written beside its place, then moved into it."""
    fresh = file.with_name(file.name + ".new")
    with open(fresh, "w", encoding="utf-8") as out:
        json.dump(manifest, out, indent=1)
        out.flush()
        os.fsync(out.fileno())
    os.replace(fresh, file)


def standing_place(vault: Vault, project: str) -> dict:
    """The place of a project that stands, from the vault alone: the root's place, with the project in it."""
    root = vault.cli(["project-frame", "{}"])
    return address.normalize_place({**root["place"], "project": {"One": project}})


def migrate(vault: Vault, ids: dict, work: Path, fixtures: dict[str, Path]) -> dict:
    """The migration. It reads what stands before each step, so that run again it changes nothing."""
    manifest_file = work / "migration-manifest.json"
    manifest = json.loads(manifest_file.read_text()) if manifest_file.exists() else {"sources": {}, "sent": {}}
    did = {"made": [], "counts": {}}

    # 1. The one project.
    named = projects_named(vault, ids["root"])
    need(len(named.get(UNIFIED, [])) <= 1, "more than one project is named Oneiron", named.get(UNIFIED))
    if named.get(UNIFIED):
        project = named[UNIFIED][0]
        seen = vault.call("project.read", project)
        # A run that stopped before its first save left a project and no manifest: the vault says both.
        place = address.normalize_place(manifest.get("place") or standing_place(vault, project))
        need(place["project"]["One"] == project, "the manifest's place is not the project's")
        lead = manifest.get("lead") or seen["lead"]
        need(lead is not None, "the project that stands has no lead", seen)
        unified = {"project": project, "home_room": seen["home_room"], "place": place, "lead": lead}
    else:
        unified = start_project(vault, ids, UNIFIED, "oneiron-lead")
        did["made"].append("project")
    project, place = unified["project"], unified["place"]
    manifest.update(place=place, lead=unified["lead"])
    save_manifest(manifest_file, manifest)
    # Said again of a room that is linked and seated, it writes nothing: a run that stopped between the two goes on.
    link_and_seat(vault, place, unified["home_room"], project, unified["lead"])

    # 2. Five rooms, each at its own sub-place, each linked to the project AT THE PROJECT'S PLACE.
    rooms = {}
    standing = vault.call("scope.read_rooms", None, place=place)
    for name in ROOMS:
        at = room_place(place, name)
        here = [row["room"] for row in standing if address.same_place(row["place"], at)]
        need(len(here) <= 1, f"more than one room stands at the place of {name}", here)
        if here:
            room = here[0]
        else:
            room = vault.call("scope.make_room", None, place=at)
            did["made"].append(f"room:{name}")
        link_and_seat(vault, at, room, project, unified["lead"], linked_at=place)
        rooms[name] = {"room": room, "place": at}

    # 3. The Corpus: two sources at the project's place, fed by folder deltas.
    known = {row["source"]: row for row in vault.call("import.read", "Sources", place=place)["Sources"]}
    profiles = {
        "memory-mirror": {"preset": "MemoryMirror", "extensions": {"md"}, "hubs": True},
        "delta-ingest": {"preset": "DeltaIngest", "extensions": {"md", "txt", "json"}, "hubs": False},
    }
    sources = {}
    for key, profile in profiles.items():
        source = manifest["sources"].get(key)
        if source is None or source not in known:
            # The folder's rule set is named with its adapter: `Routed` of the format a host's deltas feed.
            route = {"preset": profile["preset"], "rules": [], "default_project": None, "retract_mode": None}
            attach = {"adapter": {"Routed": {"format": "FolderDelta", "route": route}}, "standing": True}
            # One that a stopped run attached and did not write down is taken up, not attached beside itself.
            stands = [row["source"] for row in known.values() if row["adapter"] == attach["adapter"]]
            need(len(stands) <= 1, f"more than one source of {key} stands", stands)
            if stands:
                source = stands[0]
            else:
                source = vault.call("import.source.attach", attach, place=place)["source"]
                did["made"].append(f"source:{key}")
            manifest["sources"][key] = source
            manifest["sent"][key] = {}
            save_manifest(manifest_file, manifest)
        delta, now = folder_delta(fixtures[key], profile["extensions"], manifest["sent"][key], hubs=profile["hubs"],
                                  source=source)
        ran = vault.call("import.folder.delta", delta, place=place)
        need(ran["complete"] and not ran["left_out"], f"the delta of {key} left something out", ran["left_out"])
        manifest["sent"][key] = now
        did["counts"][key] = ran["counts"]
        sources[key] = source
        save_manifest(manifest_file, manifest)

    # 4. The repo, by name.
    bound = vault.call("import.repo.bind", {"project": project, "repo_name": REPO_NAME, "read_only": False}, place=place)

    # 5. A note and a task in every room.
    for n, name in enumerate(ROOMS):
        at = rooms[name]["place"]
        title = f"{name} room bulletin"
        note = notes_at(vault, at).get(title)
        if note is None:
            note = vault.call("notes.create", note_args(title, f"First note of the {name} room of the one project."),
                              place=at)["note"]
            did["made"].append(f"note:{name}")
        made = vault.call("tasks.create", task_args(f"w-01{n + 1:02d}", f"move the open work of {name} into its room",
                                                    f"unified/{name}"), place=at)
        if not made.get("already_stood"):
            did["made"].append(f"task:{name}")
        rooms[name].update(note=note, task=made["task"], title=title)
    save_manifest(manifest_file, manifest)
    return {"unified": unified, "rooms": rooms, "sources": sources, "bound": bound, "did": did}


def search(vault: Vault, place: dict, query: str, *, project=None, tag=None, want: int | None = 1) -> list[dict]:
    """The hits of a search. An index entry of a row that came back is owed and filled by a turn: asked until it is."""
    asked = {"query": query, "project": project, "tag": tag, "limit": 20}
    hits = []
    for _ in range(80):
        hits = vault.call("import.search", asked, place=place)["hits"]
        if want is None or len(hits) >= want:
            break
        time.sleep(0.25)
    return hits


def leaks(value, needles: list[str]) -> list[str]:
    text = json.dumps(value, ensure_ascii=False)
    return [needle for needle in needles if needle and needle in text]


def verify(vault: Vault, ids: dict, state: dict, work: Path, fixtures: dict[str, Path]) -> dict:
    unified, rooms = state["unified"], state["rooms"]
    project, place = unified["project"], unified["place"]
    out = {}

    # V1: the five rooms and the home room are visible, each at its own place, all of the one project's.
    seen = vault.call("scope.read_rooms", None, place=place)
    at = {row["room"]: address.canonical_place_json(row["place"]) for row in seen}
    want = {name: room["room"] for name, room in rooms.items()} | {"home": unified["home_room"]}
    need(set(want.values()) <= set(at), "a room of the project is not visible", want, sorted(at))
    places = {name: at[room] for name, room in want.items()}
    need(len(set(places.values())) == len(ROOMS) + 1, "two rooms share a place", places)
    for name in ROOMS:
        need(address.same_place(json.loads(places[name]), rooms[name]["place"]), f"the {name} room is at another place")
        need(json.loads(places[name])["project"] == {"One": project}, f"the {name} room is outside the project")
        need(vault.refused("scope.make_room", None, place=rooms[name]["place"]) == "scope.place_has_a_room",
             f"a second room could be made at the place of {name}")
    out["V1_rooms_visible_at_distinct_places"] = {"rooms": len(ROOMS), "home_room": 1, "distinct_places": len(set(places.values()))}

    # V2: one project named Oneiron; the five old ones stand beside it, untouched.
    named = projects_named(vault, ids["root"])
    need(named.get(UNIFIED) == [project], "the vault does not hold exactly one project named Oneiron", named.get(UNIFIED))
    need(all(len(named.get(name, [])) == 1 for name in LEGACY), "an old project is missing or doubled", named)
    out["V2_single_project"] = {"named_oneiron": 1, "old_projects_standing": len(LEGACY), "project": project}

    # V3, V4: every room's note and task are readable in that room, and in no other room.
    for name in ROOMS:
        room = rooms[name]
        titles = notes_at(vault, room["place"])
        need(titles.get(room["title"]) == room["note"], f"the note of the {name} room is not listed there", titles)
        brief = vault.call("notes.brief.view", {"note": room["note"]}, place=room["place"])
        need(name in brief["text"], f"the note of the {name} room does not read back", brief)
        others = [other for other in ROOMS if other != name and rooms[other]["title"] in titles]
        need(not others, f"the {name} room lists the notes of other rooms", others)
        task = vault.call("tasks.get", {"task": room["task"]}, place=room["place"])
        need(task["task"] == room["task"], f"the task of the {name} room does not read back", task)
        listed = tasks_at(vault, room["place"])
        need(room["task"] in listed, f"the task of the {name} room is not listed there")
        need(not (listed & {rooms[other]["task"] for other in ROOMS if other != name}), f"the {name} room lists other rooms' tasks")
    out["V3_notes_accessible"] = {"rooms_with_their_note": len(ROOMS)}
    out["V4_tasks_accessible"] = {"rooms_with_their_task": len(ROOMS)}

    # V5: the corpus is indexed and searchable by chunk.
    documents = {}
    for key, source in state["sources"].items():
        for batch in vault.call("import.read", {"Batches": {"source": source}}, place=place)["Batches"]:
            for item in vault.call("import.read", {"Items": {"batch": batch["batch"]}}, place=place)["Items"]:
                if item["document"] is not None:
                    seen_doc = vault.call("import.read", {"Document": {"document": item["document"]}}, place=place)["Document"]
                    documents[item["document"]] = {"source": key, "state": item["state"], **seen_doc}
    by_title = {doc["title"]: doc for doc in documents.values()}
    hit = search(vault, place, MARK_CHUNK)
    need(len(hit) == 1 and hit[0]["chunk"] is not None, "the marked section was not found as one chunk", hit)
    lesson = documents[hit[0]["document"]]
    need(lesson["title"] == "Rollback lesson" and hit[0]["heading"] == "Drill 33", "the chunk hit is not the marked section", hit)
    cut = vault.call("import.read", {"Chunks": {"document": hit[0]["document"]}}, place=place)["Chunks"]["chunks"]
    need(len(cut) > 1 and all(len(c["text"].encode()) <= CHUNK_MAX_BYTES for c in cut), "the page is not cut into bounded chunks",
         [len(c["text"].encode()) for c in cut])
    the_chunk = [c for c in cut if c["chunk"] == hit[0]["chunk"]]
    need(len(the_chunk) == 1 and MARK_CHUNK in the_chunk[0]["text"], "the hit's chunk does not hold the marked words")
    need(sorted(lesson["tags"]) == sorted(["memory-mirror", "type:lesson", "file:lesson-rollback", "hub:hub-engine"]),
         "the memory page is not tagged as the mirror tags it", lesson["tags"])
    # A kind that is not cut into chunks is still found, as a whole document.
    rules = search(vault, place, MARK_RULES)
    need(len(rules) == 1 and rules[0]["chunk"] is None and documents[rules[0]["document"]]["note_type"] == "rules",
         "the rules page was not found as a whole document", rules)
    need(vault.call("import.read", {"Chunks": {"document": rules[0]["document"]}}, place=place)["Chunks"]["chunks"] == [],
         "a rules page was cut into chunks")
    # Nothing is cut off at 480 000 bytes: the last paragraph of the long page is found, in a chunk.
    long_hit = search(vault, place, MARK_LONG)
    need(len(long_hit) == 1 and long_hit[0]["chunk"] is not None, "the end of the long page was not found", long_hit)
    long_doc = documents[long_hit[0]["document"]]
    # ("kernel" is one of the rule set's research topic words: a numbered study that says it is a Research Lab page.)
    need(len(long_doc["text"].encode()) > 480_000 and long_doc["project"] == "Research Lab", "the long page is not whole",
         len(long_doc["text"]), long_doc["project"])
    long_cut = vault.call("import.read", {"Chunks": {"document": long_hit[0]["document"]}}, place=place)["Chunks"]["chunks"]
    need(len(long_cut) >= 480_000 // CHUNK_MAX_BYTES and all(len(c["text"].encode()) <= CHUNK_MAX_BYTES for c in long_cut),
         "the long page is not cut into bounded chunks", len(long_cut))
    # Routing: the projects and tags of the delta ingest's rule set, and the search's own filters.
    routed = {
        "[Delta] Benchmark drift": ("Research Lab", {"source:delta-ingest", "study:s042", "kind:study-report"}),
        "[Delta] Grant landscape": ("House Research", {"source:delta-ingest", "study:s051", "kind:study-report"}),
        "[Delta] Journal compaction": ("Oneiron Engine", {"source:delta-ingest"}),
        "[Delta] Compiler hits": ("Research Lab", {"source:delta-ingest", "kind:research-hits"}),
    }
    for title, (want_project, want_tags) in routed.items():
        doc = by_title.get(title)
        need(doc is not None, f"the delta page {title!r} did not land", sorted(by_title))
        need(doc["project"] == want_project and want_tags <= set(doc["tags"]), f"{title!r} is routed otherwise",
             doc["project"], doc["tags"])
    need("Draft 5" in by_title["[Delta] Compiler hits"]["text"], "the page of the rolling drafts is not its highest draft")
    need(any(doc["project"] == "Jobs & Grants" for doc in documents.values()), "no page was routed to Jobs & Grants")
    need(any(doc["title"].startswith("[Delta Record] ") for doc in documents.values()), "the JSON record did not land as a page")
    benchmark = search(vault, place, "benchmark", project="Research Lab")
    need(benchmark and all(h["project"] == "Research Lab" for h in benchmark), "the project filter of the search does not hold", benchmark)
    need(search(vault, place, "benchmark", project="Jobs & Grants", want=None) == [], "a page was found under another project")
    mirror = search(vault, place, "rollback", tag="memory-mirror")
    need(mirror and all(documents[h["document"]]["source"] == "memory-mirror" for h in mirror), "the tag filter does not hold")
    need(search(vault, place, "rollback", tag="source:delta-ingest", want=None) == [], "a memory page was found under the delta ingest's tag")
    # What the incremental deltas did: an edit superseded, a page that left is kept readable and marked gone.
    need(search(vault, place, MARK_EDIT), "the second version of the edited page is not found")
    need(search(vault, place, MARK_OLD, want=None) == [], "the first version of the edited page is still found")
    gone = search(vault, place, MARK_GONE)
    need(len(gone) == 1 and documents[gone[0]["document"]]["state"] == "Retracted",
         "the page that left its folder is not kept readable and marked gone", gone)
    chunk_rows = sum(len(vault.call("import.read", {"Chunks": {"document": d}}, place=place)["Chunks"]["chunks"]) for d in documents)
    out["V5_corpus_indexed_and_searchable_by_chunk"] = {
        "sources": len(state["sources"]), "documents": len(documents), "chunks": chunk_rows,
        "chunk_hit_heading": hit[0]["heading"], "long_page_bytes": len(long_doc["text"].encode()),
        "long_page_chunks": len(long_cut), "projects": sorted({doc["project"] for doc in documents.values() if doc["project"]}),
    }

    # V6: the repo is bound by name, and no path of this machine is anywhere in what the vault gives back.
    listed = vault.call("import.repo.list", {}, place=place)
    need(listed["bindings"] == [{"project": project, "repo_name": REPO_NAME, "read_only": False}], "the repo is not bound as asked", listed)
    refused = {}
    for bad in [f"/var/example/work-tree/{REPO_NAME}", f"../{REPO_NAME}", f"repos/{REPO_NAME}", f"C:\\code\\{REPO_NAME}", ".."]:
        refused[bad] = vault.refused("import.repo.bind", {"project": project, "repo_name": bad, "read_only": False}, place=place)
        need(refused[bad] == "import.repo_name_refused", f"a repo name that is a path was not refused: {bad}", refused[bad])
    need(vault.refused("import.folder.delta", {"source": state["sources"]["delta-ingest"], "complete": False, "deleted": [],
                                                 "items": [{"id": str(fixtures["delta-ingest"] / "x.md"), "sha256": [0] * 32,
                                                            "bytes": [], "mtime_ms": 0, "tags": []}]},
                       place=place) == "import.host_path_refused", "a delta that names a host path was not refused")
    needles = [str(work), str(fixtures["memory-mirror"]), str(fixtures["delta-ingest"]), str(Path.home()), "/tmp/", "/var/example/"]
    given_back = {
        "repo": listed, "sources": vault.call("import.read", "Sources", place=place),
        "documents": [{k: v for k, v in doc.items() if k != "text"} for doc in documents.values()],
        "rooms": seen, "manifest": json.loads((work / "migration-manifest.json").read_text())["sent"],
    }
    found = leaks(given_back, needles)
    need(not found, "a path of this machine is in what the vault gives back", found)
    # The vault's own files are searched too. That search proves something only where the store keeps a page's
    # words in the clear; where it does not (this build's store does not), it is said so and nothing is claimed
    # from it: the proof is what the vault gives back above, and the pack's own test, which reads every table.
    raw = scan_store(vault.data, [MARK_RULES.encode(), *[n.encode() for n in needles[:3]]])
    in_the_clear = raw[MARK_RULES.encode()] > 0
    need(all(raw[n.encode()] == 0 for n in needles[:3]), "a fixture folder's path is in the store's files", {k.decode(): v for k, v in raw.items()})
    out["V6_repo_bound_leak_free"] = {"repo_name": REPO_NAME, "path_names_refused": len(refused), "host_paths_in_answers": 0,
                                      "host_path_delta_refused": True, "store_files_hold_words_in_the_clear": in_the_clear,
                                      "host_paths_in_store_files": 0 if in_the_clear else "not provable from the files"}
    return out


def scan_store(data: Path, needles: list[bytes]) -> dict[bytes, int]:
    counts = dict.fromkeys(needles, 0)
    for path in data.rglob("*"):
        if path.is_file() and not path.is_symlink():
            blob = path.read_bytes()
            for needle in needles:
                counts[needle] += blob.count(needle)
    return counts


def copy_keys(keys: Path, to: Path) -> int:
    """The key folder's files, copied while the vault is live. Its door (a socket) is the running vault's own."""
    copied = 0
    for path in sorted(keys.rglob("*")):
        target = to / path.relative_to(keys)
        mode = path.lstat().st_mode
        if stat.S_ISDIR(mode):
            target.mkdir(parents=True, exist_ok=True)
            os.chmod(target, stat.S_IMODE(mode))
        elif stat.S_ISREG(mode):
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, target)
            copied += 1
    os.chmod(to, 0o700)
    return copied


def applied_receipts(vault: Vault, verb: str, since_ms: int) -> set[str]:
    """The calls of a job's own body from a moment on that say `Applied`, by the vault's own list, page after page. The
    machine's receipts of the same name are the claim and the end of the try, and are not counted."""
    found, after = set(), None
    while True:
        page = vault.call("vault.receipts", {"from": since_ms, "to": int(time.time() * 1000) + 60_000, "after": after})
        found |= {row["call"] for row in page["receipts"]
                  if row["verb"] == verb and row["end"] == "Applied" and row["actor"]["kind"] == "Pack"}
        after = page.get("next")
        if not after:
            return found


def machine_of(vault: Vault) -> str:
    return json.loads(vault.program(["status"]).stdout)["machine"]


def fires_again(vault: Vault, home: str, pre_due: dict, restored_due: dict) -> dict:
    """The restored vault joins as the one home, and a job that came with the image runs there.

    `import.rescan` is the job that can be waited for: its cadence is a Setting, and a change of it arms the standing
    row again. The other two are days away, so a try that is claimed after the change is the rescan's.
    """
    need(machine_of(vault) != home, "the restored vault acts as the home before its join")
    vault.call("replica.no_other_machine_left")
    joined = vault.settled()
    need(machine_of(vault) == home, "the restored vault is not the home machine after its join", machine_of(vault), home)
    need(scheduled(joined) == pre_due, "the join changed what is scheduled", pre_due, scheduled(joined))
    tries = rows_in(joined, "run.try")
    # The vault of the image ran the rescan too, and its receipts came with it.
    came = applied_receipts(vault, "import.rescan", 0)
    need(tries == 0, "a job ran before its time came", tries)
    vault.call("setting.set", {"key": RESCAN_EVERY, "place": "Vault", "value": {"Map": {"every_ms": {"Int": RESCAN_FAST_MS}}}})
    began = time.time()
    while True:
        count = vault.whole_count()
        fired = rows_in(count, "run.try") - tries
        # Two tries: the second one shows that the first armed the job again.
        if fired >= 2:
            break
        need(time.time() - began < 60, "no scheduled job ran on the restored home", scheduled(count), fired)
        time.sleep(0.5)
    need(scheduled(count) == pre_due, "a job that ran was not armed again", pre_due, scheduled(count))
    # A try says that some job began; the receipt says which one, and that its act was applied.
    while len(applied := applied_receipts(vault, "import.rescan", int(began * 1000)) - came) < 2:
        need(time.time() - began < 60, "the rescan that fired left no applied receipts", len(applied))
        time.sleep(0.5)
    return {"jobs": SCHEDULED, "rows_pre_image": pre_due, "rows_restored": restored_due, "rows_after_firing": scheduled(count),
            "joined_by": "replica.no_other_machine_left", "home_machine_only_after_the_join": True, "fired": "import.rescan", "cadence_key": RESCAN_EVERY,
            "cadence_ms": RESCAN_FAST_MS, "run_try_delta": fired, "applied_receipts_of_the_fired_job": len(applied),
            "seconds_to_two_firings": round(time.time() - began, 1)}


# --------------------------------------------------------------------------------------------------------------

def rehearse(oneiron: str, work: Path, report: dict) -> None:
    live = Vault(oneiron, work, work / "live" / "data", work / "live" / "keys", "live")
    (work / "live").mkdir()
    fixtures = {"memory-mirror": work / "fixtures" / "memory-mirror", "delta-ingest": work / "fixtures" / "delta-ingest"}
    rollback: Vault | None = None
    try:
        say("[0] a scratch vault")
        live.make()
        status = live.start()
        need(status["rooted"] is True, "the scratch vault is not rooted", status)
        for pack in PACKS:
            live.cli(["install", pack])
        for _ in range(120):
            listed = live.program(["call", "pack.list_verbs", "null"])
            verbs = {v["name"] for v in (json.loads(listed.stdout).get("output") or [])} if listed.returncode == 0 else set()
            if VERBS <= verbs:
                break
            time.sleep(0.5)
        need(VERBS <= verbs, "a verb the rehearsal needs is not installed", sorted(VERBS - verbs))
        root = live.cli(["project-frame", "{}"])
        root_place = address.normalize_place(root["place"])
        ids = {"owner": status["first_person"], "machine": status["machine"], "root": root["project"], "world": root_place["world"]}
        report["vault"] = {"vault": status["vault"][:12], "packs": PACKS, "scratch": "a fresh folder under the scratch parent"}
        say(f"  vault {status['vault'][:12]} with {', '.join(PACKS)} installed")

        say("[1] the fragmented state: five separate Oneiron projects")
        seeded = seed_fragmented(live, ids)
        check_fragmented(live, ids, seeded)

        say("[2] the way back, taken while the vault is LIVE: an image and the key folder")
        pre_keys, image = work / "pre" / "keys", work / "pre" / "vault.image"
        pre_keys.mkdir(parents=True)
        for attempt in range(20):
            before = live.settled()
            key_files = copy_keys(live.keys, pre_keys)
            backup = json.loads(live.program(["host", "backup", str(live.data), str(live.keys), str(image), "--force"],
                                             door=False).stdout or "{}")
            need(backup.get("form") == "Backup", "the image was not written", backup)
            after = live.whole_count()
            if before["commit"] == after["commit"] and not table_drift(before, after):
                break
        need(before["commit"] == after["commit"], "the vault did not stand still around its backup")
        need(live.door.poll() is None, "the vault was not live when its image was written")
        pre = {"commit": before["commit"], "image_seq": backup["seq"], "tables": tables_of(before),
               "rows": sum(rows for rows, _ in tables_of(before).values())}
        need(backup["seq"] == before["commit"], "the image is not of the commit that was counted", backup["seq"], before["commit"])
        pre_due = scheduled(before)
        need(set(pre_due.values()) == {len(SCHEDULED)}, "the vault does not schedule the jobs of its packs, each once", pre_due)
        report["pre_migration_image"] = {"seq": backup["seq"], "content": backup["content"], "bytes": backup["bytes"],
                                         "blobs": backup["blobs"], "key_files_copied": key_files, "taken_live": True,
                                         "tables": len(pre["tables"]), "rows": pre["rows"]}
        say(f"  image of seq {backup['seq']} ({backup['bytes']} bytes), {key_files} key files copied, {pre['rows']} rows in {len(pre['tables'])} tables")

        say("[3] the migration: ONE project, five rooms, the Corpus, the repo, a note and a task in every room")
        memory_mirror_fixture(fixtures["memory-mirror"])
        delta_ingest_fixture(fixtures["delta-ingest"])
        state = migrate(live, ids, work, fixtures)
        first = state["did"]
        need(first["counts"]["memory-mirror"]["landed"] == 9 and first["counts"]["delta-ingest"]["landed"] == 7,
             "the first deltas did not land every page", first["counts"])
        say(f"  made: {', '.join(first['made'])}")
        say(f"  first deltas: {json.dumps(first['counts'])}")
        # The folders change, as folders do: an edit, a higher draft, a page that leaves.
        (fixtures["memory-mirror"] / "fact-chunk-ceiling.md").write_text(
            "---\ntype: fact\ntitle: Chunk ceiling\ntags: [corpus, chunks]\n---\n"
            f"A corpus chunk holds at most 8192 bytes. Measured again in the {MARK_EDIT}.\n", encoding="utf-8")
        (fixtures["memory-mirror"] / "scratch-note.md").unlink()
        (fixtures["delta-ingest"] / "research-brief-compiler-hits-DRAFT-005.md").write_text(
            "# Compiler hits\n\nDraft 5: eight compiler papers.\n", encoding="utf-8")
        state = migrate(live, ids, work, fixtures)
        second = state["did"]
        need(second["made"] == [], "the second run of the migration made something again", second["made"])
        w, a = second["counts"]["memory-mirror"], second["counts"]["delta-ingest"]
        need((w["superseded"], w["retracted"], w["landed"], w["known"]) == (1, 1, 0, 7), "the memory mirror's delta is not one edit and one page gone", w)
        need((a["superseded"], a["retracted"], a["landed"], a["known"]) == (1, 0, 0, 6), "the delta ingest's delta is not one higher draft", a)
        say(f"  incremental deltas (an edit, a page gone, a higher draft): {json.dumps(second['counts'])}")
        report["migration"] = {"first_run_made": first["made"], "first_deltas": first["counts"], "incremental_deltas": second["counts"],
                               "project": state["unified"]["project"], "rooms": {n: r["room"] for n, r in state["rooms"].items()}}

        say("[4] V1..V6 on the migrated vault")
        checks = verify(live, ids, state, work, fixtures)
        check_fragmented(live, ids, seeded)
        for name, what in checks.items():
            say(f"  {name}: {json.dumps(what)}")

        say("[5] V7: the whole migration run again changes no row")
        still = live.settled()
        again = migrate(live, ids, work, fixtures)
        moved = live.settled()
        drift = table_drift(still, moved)
        need(again["did"]["made"] == [], "the run again made something", again["did"]["made"])
        for key, counts in again["did"]["counts"].items():
            need(counts["landed"] == counts["superseded"] == counts["retracted"] == counts["left_out"] == 0 and counts["known"] == counts["seen"],
                 f"the delta of {key} run again is not all known", counts)
        content_drift = {name: change for name, change in drift.items() if name not in CALL_LEDGER}
        need(not content_drift, "a table changed when the migration was run again", content_drift)
        need(verify(live, ids, again, work, fixtures) == checks, "the checks read otherwise after the run again")
        checks["V7_idempotent_rerun_zero_drift"] = {
            "tables_compared": len(tables_of(still)), "content_tables_compared": len(set(tables_of(still)) - CALL_LEDGER),
            "content_tables_changed": 0, "content_rows": sum(r for t, (r, _) in tables_of(moved).items() if t not in CALL_LEDGER),
            "call_ledger_tables_that_grew": sorted(drift), "made_again": again["did"]["made"],
            "deltas_run_again": again["did"]["counts"]}
        say(f"  V7_idempotent_rerun_zero_drift: {json.dumps(checks['V7_idempotent_rerun_zero_drift'])}")
        post = live.settled()

        say("[6] V8, Drill A: the true rollback. The image restored into a fresh folder is the vault as it was")
        live.stop()
        rollback = Vault(oneiron, work, work / "rollback" / "data", pre_keys, "rollback")
        (work / "rollback").mkdir()
        restored = json.loads(rollback.program(["host", "restore", str(rollback.data), str(pre_keys), str(image)], door=False).stdout or "{}")
        need(restored.get("mode") == "empty", "the image was not restored into an empty folder", restored)
        back = rollback.start()
        need(back["rooted"] is True and back["vault"] == status["vault"], "the restored vault is another vault", back)
        count = rollback.settled()
        restored_due = scheduled(count)
        need(restored_due == pre_due, "what was scheduled did not come back with the image", pre_due, restored_due)
        rolled = table_drift({"tables": [{"table": t, "rows": r, "digest": d} for t, (r, d) in pre["tables"].items()]}, count)
        written = {name: change for name, change in rolled.items() if name not in MACHINE_RUN_STATE}
        report["rollback_run_state_tables_that_differ"] = {
            name: {"rows_pre_image": a[0] if a else 0, "rows_restored": b[0] if b else 0} for name, (a, b) in rolled.items()}
        need(not written, "the restored vault is not the vault the image was taken of", written)
        compared = set(pre["tables"]) - MACHINE_RUN_STATE
        need(WRITTEN <= compared and WRITTEN <= set(tables_of(count)), "the tables that hold what was written were not compared",
             sorted(WRITTEN - compared))
        named = check_fragmented(rollback, ids, seeded)
        need(UNIFIED not in named, "the restored vault holds the unified project", named.get(UNIFIED))
        need(rollback.call("import.read", "Sources", place=root_place)["Sources"] == [], "the restored vault holds a corpus source")
        checks["V8_drill_a_true_rollback"] = {
            "image_seq": backup["seq"], "pre_image_commit": pre["commit"], "restore_mode": restored["mode"],
            "restored_commit": restored["seq"], "tables_in_pre_image": len(pre["tables"]),
            "written_tables_compared": len(compared), "written_tables_that_differ": 0,
            "written_rows_pre_image": sum(pre["tables"][t][0] for t in compared),
            "written_rows_restored": sum(tables_of(count)[t][0] for t in compared),
            "run_state_tables_that_differ": sorted(rolled),
            "old_projects_back": len(LEGACY), "unified_project_present": False, "corpus_sources_present": 0}
        say(f"  V8_drill_a_true_rollback: {json.dumps(checks['V8_drill_a_true_rollback'])}")
        checks["V8_schedule_rearmed"] = fires_again(rollback, ids["machine"], pre_due, restored_due)
        say(f"  V8_schedule_rearmed: {json.dumps(checks['V8_schedule_rearmed'])}")
        rollback.stop()
        rollback = None
        # The drill took nothing from the migrated vault: it opens again as it was left.
        live.start()
        reopened = live.settled()
        changed = {name: change for name, change in table_drift(post, reopened).items() if name not in MACHINE_RUN_STATE}
        need(not changed, "the migrated vault changed over the drill", changed)
        checks["V8_drill_a_true_rollback"]["migrated_vault_unchanged_after_drill"] = True
        need(verify(live, ids, again, work, fixtures) == {k: v for k, v in checks.items() if k[:2] in ("V1", "V2", "V3", "V4", "V5", "V6")},
             "the migrated vault reads otherwise after the drill")
        say("  the migrated vault opened again unchanged after the drill")
        live.stop()
        report["checks"] = checks
    finally:
        live.kill()
        if rollback is not None:
            rollback.kill()


def folders_named(said: list[str]) -> list[Path]:
    """The folders of `--never-under` and its variable: each word is one folder or several with commas between."""
    return [Path(name.strip()).expanduser().resolve() for word in said for name in word.split(",") if name.strip()]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--oneiron", default=os.environ.get("M1_PROGRAM"), help="the built oneiron program (or M1_PROGRAM)")
    parser.add_argument("--scratch-parent", default=tempfile.gettempdir(), help="where the scratch folder is made (default: the temp folder)")
    parser.add_argument("--keep", action="store_true", help="keep the scratch folder")
    parser.add_argument("--never-under", action="append", default=[], metavar="FOLDER",
                        help="a folder the scratch folder is never made under, such as where a vault in use lives: said again, or "
                             f"several with commas between (and {NEVER_UNDER_ENV}); none by default")
    args = parser.parse_args()
    if not args.oneiron or not Path(args.oneiron).is_file():
        print("name the built oneiron program: --oneiron <path> (this rehearsal builds nothing)", file=sys.stderr)
        return 2
    oneiron = str(Path(args.oneiron).resolve())
    parent = Path(args.scratch_parent).resolve()
    if any(parent.is_relative_to(never) for never in folders_named([*args.never_under, os.environ.get(NEVER_UNDER_ENV, "")])):
        print(f"the scratch folder is never made under {parent}", file=sys.stderr)
        return 2
    os.umask(0o077)
    work = Path(tempfile.mkdtemp(prefix="unified-oneiron.", dir=parent))
    report: dict = {"rehearsal": "unified oneiron project", "green": False}
    started = time.time()
    try:
        rehearse(oneiron, work, report)
        report["green"] = True
    except Red as red:
        report["red"] = str(red)
    except (subprocess.TimeoutExpired, OSError, KeyError, json.JSONDecodeError) as broke:
        report["red"] = f"{type(broke).__name__}: {broke}"
    finally:
        report["seconds"] = round(time.time() - started, 1)
        if args.keep:
            report["scratch_kept"] = str(work)
        else:
            shutil.rmtree(work, ignore_errors=True)
    say("report:")
    say(json.dumps(report, indent=1, sort_keys=True))
    if report["green"]:
        say(GREEN)
        return 0
    print(f"unified oneiron project rehearsal RED: {report['red']}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())

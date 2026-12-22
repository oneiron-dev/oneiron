//! Private jobs/grants desk integration against the linked Home program (`oneiron`).

use core_pack_api::base::fingerprint::Id;
use host_home as _;
use host_node::door::{self, OwnKey};
use pack_artifacts::forms::{FileVersion, Upload, Uploaded};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const DRIVER: &str = r##"
import ast
import copy
import importlib.util
import io
import json
import os
import subprocess
import sys
import tempfile
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

cfg = json.load(sys.stdin)
desk_path = Path(cfg["desk_path"])
spec = importlib.util.spec_from_file_location("jg_desk_module", desk_path)
desk = importlib.util.module_from_spec(spec)
spec.loader.exec_module(desk)

PRIVATE_WORDS = (
    "PRIVATE_NOTE_SECRET",
    "PRIVATE_SOURCE_SECRET",
    "PRIVATE_TERMS_SECRET",
    "PRIVATE_NEXT_SECRET",
    "PRIVATE_RULING_SECRET",
    "PRIVATE_WAIT_SECRET",
    "PRIVATE_EVIDENCE_SECRET",
    "VOTE_WORDS_SECRET",
    "VOTE_NOTE_SECRET",
    "FILE_META_SECRET",
)
PRIVATE_CASE_KEYS = ("notes", "source", "terms", "next", "ruling", "waits", "evidence")


def encode(value):
    return json.dumps(value, sort_keys=True, allow_nan=False, separators=(",", ":"))


def assert_no_leaks(obj, allow_file_text=False):
    raw = encode(obj)
    for word in PRIVATE_WORDS:
        assert word not in raw, f"leaked {word} in {raw}"
    if not allow_file_text:
        assert "FILE_BODY_SECRET" not in raw, f"leaked file body in {raw}"


def call_desk(op, args, port):
    out_buf = io.StringIO()
    err_buf = io.StringIO()
    with redirect_stdout(out_buf), redirect_stderr(err_buf):
        res = desk.run(op, args, port)
    stdout_s = out_buf.getvalue()
    stderr_s = err_buf.getvalue()
    for word in PRIVATE_WORDS + ("FILE_BODY_SECRET",):
        assert word not in stdout_s and word not in stderr_s, (stdout_s, stderr_s)
    return res


def assert_shape(res, expected_status=None, is_lead=True):
    assert type(res) is dict, res
    assert set(res.keys()) == {"status", "reason", "outputs", "data"}, res
    assert res["status"] in ("done", "held", "refused", "conflict", "unknown"), res
    assert type(res["reason"]) is str and res["reason"], res
    encode(res)
    if res["status"] != "done":
        assert res["outputs"] == {} or res["outputs"] == [], res
        assert res["data"] is None, res
    elif is_lead:
        assert type(res["outputs"]) is dict, res
    if expected_status is not None:
        assert res["status"] == expected_status, (expected_status, res)
    return res


def make_ctx(
    vault_id,
    place,
    room,
    lead_id,
    principal,
    route,
    rights,
    now_ms=1_700_000_000_000,
    limits=None,
    event_id="ev-default",
):
    return {
        "vault": vault_id,
        "place": place,
        "room": room,
        "lead": lead_id,
        "principal": principal,
        "route": route,
        "rights": rights,
        "now_ms": now_ms,
        "stop_revision": "stop-1",
        "limits": {} if limits is None else dict(limits),
        "policy_revision": "pol-1",
        "event_id": event_id,
    }


def lead_rights(paused=False, ops=("track", "prepare", "table", "handoff")):
    r = {"paused": paused}
    for op in ops:
        r[f"desk.{op}"] = True
    return r


def owner_rights(paused=False, allow_open=True):
    r = {"paused": paused}
    if allow_open:
        r["desk.open"] = True
    return r


class VaultClient:
    def __init__(self, program, door_path, place, expected_actor, seat_folder=None):
        self.program = program
        self.door_path = door_path
        self.place = place
        self.expected_actor = expected_actor
        self.seat_folder = seat_folder

    def call(self, verb, args=None):
        cmd = [self.program]
        if self.seat_folder is not None:
            cmd += ["--as", self.seat_folder]
        cmd += ["call", verb, "--place", encode(self.place), "--args-stdin"]
        proc = subprocess.run(
            cmd,
            input=encode(args).encode("utf-8"),
            capture_output=True,
            env={"ONEIRON_DOOR": self.door_path},
        )
        if not proc.stdout:
            return {"ok": False, "status": "held", "reason": "door_unavailable"}
        reply = json.loads(proc.stdout.decode("utf-8"))
        if proc.returncode != 0 or reply.get("answer") != "done":
            ans = reply.get("answer", "refused")
            mapped = "held" if ans == "held" else "refused"
            return {"ok": False, "status": mapped, "reason": reply.get("word", mapped)}
        receipt = reply["receipt"]
        assert receipt["place"] == self.place, receipt
        assert receipt["actor"]["kind"] == "Person", receipt
        assert receipt["actor"]["id"] == self.expected_actor, receipt
        return {"ok": True, "output": reply["output"], "receipt": receipt}


class HomePort:
    __slots__ = (
        "_client", "_ctx", "_room", "_owner_id", "_file_meta",
        "_seq", "_sent_proofs", "read_log", "commit_log", "handoff_log",
    )

    def __init__(self, client, ctx, room, owner_id, file_meta, sent_proofs=None):
        self._client = client
        self._ctx = copy.deepcopy(ctx)
        self._room = room
        self._owner_id = owner_id
        self._file_meta = copy.deepcopy(file_meta)
        self._seq = 0
        self._sent_proofs = dict(sent_proofs or {})
        self.read_log = []
        self.commit_log = []
        self.handoff_log = []

    def __reduce__(self):
        raise TypeError("port cannot be pickled")

    def context(self):
        return copy.deepcopy(self._ctx)

    def _latest_note(self, kind, ref):
        res = self._client.call(
            "notes.list",
            {"kind": "observation", "tag": f"jg:{kind}:{ref}", "about": None, "count": None},
        )
        if not res["ok"]:
            return res
        notes = res["output"]
        return {"ok": True, "note": notes[0] if notes else None}

    def read(self, kind, ref):
        self.read_log.append((kind, ref))
        if kind == "file":
            meta = self._file_meta.get(ref)
            if meta is None:
                return {"status": "held", "reason": "missing_file"}
            ver_res = self._client.call("artifacts.versions", {"artifact": meta["key"]})
            if not ver_res["ok"]:
                return {"status": ver_res["status"], "reason": ver_res["reason"]}
            versions = ver_res["output"]
            if not versions:
                return {"status": "held", "reason": "missing_file"}
            latest = versions[-1]
            rev = f"v{latest['number']}:{latest['hash']}"
            status = "archived" if latest["archived"] else "active"
            return {
                "status": "done",
                "ref": ref,
                "rev": rev,
                "data": {
                    "name": latest["name"],
                    "mime": latest["media_type"],
                    "size": int(latest["bytes"]),
                    "inspected": meta["inspected"],
                    "status": status,
                    "case": meta["case"],
                    "metadata": copy.deepcopy(meta.get("metadata", {})),
                    "attachments": copy.deepcopy(meta.get("attachments", [])),
                    "alias_of": meta.get("alias_of"),
                    "text": meta["text"],
                },
            }
        latest_res = self._latest_note(kind, ref)
        if not latest_res["ok"]:
            return {"status": latest_res["status"], "reason": latest_res["reason"]}
        note = latest_res["note"]
        if note is None:
            return {"status": "held", "reason": "missing_record"}
        view_res = self._client.call("notes.brief.view", {"note": note["note"]})
        if not view_res["ok"]:
            return {"status": view_res["status"], "reason": view_res["reason"]}
        envelope = json.loads(view_res["output"]["text"])
        return {
            "status": "done",
            "ref": ref,
            "rev": encode(note["pin"]),
            "data": envelope["data"],
        }

    def commit(self, kind, ref, expected_rev, data):
        assert kind in ("cases", "applications"), f"unexpected commit kind: {kind}"
        if ref is None:
            assert expected_rev is None, expected_rev
            self._seq += 1
            ref = f"{kind}/{self._seq}"
        latest_res = self._latest_note(kind, ref)
        if not latest_res["ok"]:
            return {"status": latest_res["status"], "reason": latest_res["reason"]}
        current = latest_res["note"]
        current_rev = encode(current["pin"]) if current is not None else None
        if expected_rev != current_rev:
            return {"status": "conflict", "reason": "stale", "rev": current_rev}
        envelope = {"kind": kind, "ref": ref, "data": data}
        res = self._client.call(
            "notes.create",
            {
                "kind": "observation",
                "title": f"jg:{kind}:{ref}",
                "tags": [f"jg:{kind}:{ref}", f"jg:kind:{kind}"],
                "about": [],
                "text": encode(envelope),
                "overrides": {"extraction": "disabled"},
                "source": "Generated",
                "written_from": [],
                "origin": None,
            },
        )
        if not res["ok"]:
            return {"status": res["status"], "reason": res["reason"]}
        rev = encode(res["output"]["pin"])
        self.commit_log.append((kind, ref, rev, copy.deepcopy(data)))
        return {"status": "done", "ref": ref, "rev": rev}

    def handoff(self, kind, event_id, binding):
        assert kind == "owner", f"outward handoff forbidden: {kind}"
        assert set(binding.keys()) == {"action", "case", "cases"}, binding
        room_res = self._client.call(
            "talk.read.room",
            {"room": self._room, "after": None, "before": None, "count": 10},
        )
        head = None
        if room_res["ok"]:
            turns = room_res["output"].get("turns") or []
            if turns:
                head = turns[-1]["turn"]
        payload = {"kind": kind, "event_id": event_id, "binding": binding}
        post_res = self._client.call(
            "talk.turn.post",
            {
                "placing": {
                    "room": self._room,
                    "thread": None,
                    "head": head,
                    "answers": None,
                    "addressed": [{"Person": self._owner_id}],
                    "once_for": None,
                    "continues": None,
                    "regenerates": None,
                    "started_session": None,
                },
                "parts": [{"text": encode(payload), "quote": None}],
                "end": "Complete",
            },
        )
        if not post_res["ok"]:
            return {"status": post_res["status"], "reason": post_res["reason"]}
        turn_id = post_res["output"]["turn"]
        self.handoff_log.append((kind, event_id, copy.deepcopy(binding), turn_id))
        return {"status": "done", "receipt": turn_id, "ref": f"ask/{turn_id}"}

    def lookup(self, kind, event_id):
        key = (kind, event_id)
        if key in self._sent_proofs:
            p = self._sent_proofs[key]
            return {
                "status": "done",
                "kind": kind,
                "event_id": event_id,
                "receipt": p["receipt"],
                "ref": p["ref"],
            }
        return {"status": "unknown", "receipt": None, "ref": None}


class SyntheticPort:
    def __init__(self, ctx):
        self._ctx = copy.deepcopy(ctx)
        self.store = {}
        self.proofs = {}
        self.handoffs = {}
        self.read_log = []
        self.commit_log = []
        self.handoff_log = []
        self.force_handoff_status = None
        self.raise_on_context = False
        self.raise_on_read = False
        self.raise_on_commit = False
        self.raise_on_handoff = False
        self._seq = 0

    def __reduce__(self):
        raise TypeError("port cannot be pickled")

    def put(self, kind, ref, rev, data):
        self.store[(kind, ref)] = {"ref": ref, "rev": rev, "data": copy.deepcopy(data)}
        return {"ref": ref, "rev": rev}

    def context(self):
        if self.raise_on_context:
            raise RuntimeError("context boom")
        return copy.deepcopy(self._ctx)

    def read(self, kind, ref):
        self.read_log.append((kind, ref))
        if self.raise_on_read:
            raise RuntimeError("read boom")
        rec = self.store.get((kind, ref))
        if rec is None:
            return {"status": "held", "reason": "not found"}
        return {
            "status": "done",
            "ref": rec["ref"],
            "rev": rec["rev"],
            "data": copy.deepcopy(rec["data"]),
        }

    def commit(self, kind, ref, expected_rev, data):
        assert kind in ("cases", "applications"), kind
        if self.raise_on_commit:
            raise RuntimeError("commit boom")
        if ref is None:
            assert expected_rev is None, expected_rev
            self._seq += 1
            ref = f"{kind}/{self._seq}"
        cur = self.store.get((kind, ref))
        cur_rev = cur["rev"] if cur is not None else None
        if expected_rev != cur_rev:
            return {"status": "conflict", "reason": "stale", "rev": cur_rev}
        self._seq += 1
        rev = f"rev-{self._seq}"
        self.store[(kind, ref)] = {"ref": ref, "rev": rev, "data": copy.deepcopy(data)}
        self.commit_log.append((kind, ref, rev, copy.deepcopy(data)))
        return {"status": "done", "ref": ref, "rev": rev}

    def handoff(self, kind, event_id, binding):
        assert kind == "owner", kind
        if self.raise_on_handoff:
            raise RuntimeError("handoff boom")
        self.handoff_log.append((kind, event_id, copy.deepcopy(binding)))
        if self.force_handoff_status is not None:
            return {"status": self.force_handoff_status, "receipt": None, "ref": None}
        prev = self.handoffs.get((kind, event_id))
        if prev is not None and prev != binding:
            return {"status": "conflict", "receipt": None, "ref": None}
        self.handoffs[(kind, event_id)] = copy.deepcopy(binding)
        return {"status": "done", "receipt": f"rcpt-{event_id}", "ref": f"ho/{event_id}"}

    def lookup(self, kind, event_id):
        p = self.proofs.get((kind, event_id))
        if p is None:
            return {"status": "unknown", "receipt": None, "ref": None}
        return {
            "status": "done",
            "kind": kind,
            "event_id": event_id,
            "receipt": p["receipt"],
            "ref": p["ref"],
        }


def check_static_and_isolated():
    assert desk.PAGE == "/pages/job-applications/"
    src = desk_path.read_text(encoding="utf-8")
    tree = ast.parse(src)
    stdlib = set(sys.stdlib_module_names)
    forbidden = {"pickle", "_pickle", "marshal", "shelve", "copyreg"}
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            for alias in node.names:
                root = alias.name.split(".")[0]
                assert root in stdlib and root not in forbidden, alias.name
        elif isinstance(node, ast.ImportFrom):
            assert node.level == 0, "no relative imports"
            root = (node.module or "").split(".")[0]
            assert root in stdlib and root not in forbidden, node.module
    with tempfile.TemporaryDirectory() as tmp:
        env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "LANG": "C.UTF-8",
            "HOME": tmp,
            "TMPDIR": tmp,
        }
        code = (
            "import importlib.util, json, sys\n"
            f"spec = importlib.util.spec_from_file_location('m', {str(desk_path)!r})\n"
            "m = importlib.util.module_from_spec(spec)\n"
            "spec.loader.exec_module(m)\n"
            "res = m.run('bogus', {}, None)\n"
            "assert res['status'] == 'refused' and res['data'] is None\n"
        )
        proc = subprocess.run(
            [sys.executable, "-I", "-B", "-c", code],
            cwd=tmp,
            env=env,
            capture_output=True,
            text=True,
        )
        assert proc.returncode == 0, (proc.stdout, proc.stderr)
        assert proc.stdout == "" and proc.stderr == "", (proc.stdout, proc.stderr)


def case_entry(
    cid,
    kind,
    title,
    stage,
    deadline_ms,
    timezone="UTC",
    rolling=False,
    equity=False,
    sent_event=None,
):
    entry = {
        "id": cid,
        "kind": kind,
        "title": title,
        "stage": stage,
        "deadline_ms": deadline_ms,
        "timezone": timezone,
        "rolling": rolling,
        "equity": equity,
        "notes": "PRIVATE_NOTE_SECRET",
        "source": "PRIVATE_SOURCE_SECRET",
        "terms": "PRIVATE_TERMS_SECRET",
        "next": "PRIVATE_NEXT_SECRET",
        "ruling": "PRIVATE_RULING_SECRET",
        "waits": ["PRIVATE_WAIT_SECRET"],
        "evidence": ["PRIVATE_EVIDENCE_SECRET"],
    }
    if sent_event is not None:
        entry["sent_event"] = sent_event
    return entry


def test_synthetic_contract():
    now = 1_700_000_000_000
    lead = "lead-person"
    owner = "owner-person"
    base_lead = make_ctx(
        "v1", "p1", "r1", lead, lead,
        {"kind": "bus", "from": lead, "to": owner},
        lead_rights(), now_ms=now, limits={"file_max_bytes": 100}, event_id="ev-ho-1",
    )
    base_owner = make_ctx(
        "v1", "p1", "r1", lead, owner,
        {"kind": "addressed", "from": owner, "to": owner},
        owner_rights(), now_ms=now, limits={"file_max_bytes": 100}, event_id="ev-open-1",
    )

    # 1. Unknown op, bare-string route, missing rights, wrong route/principal, paused.
    p = SyntheticPort(base_lead)
    assert_shape(call_desk("unknown_op", {}, p), "refused")
    assert_shape(call_desk(123, {}, p), "refused")

    # Bare string route (superseded old contract) MUST be refused.
    bad_ctxs = [
        ("refused", {**base_lead, "route": "lead"}),
        ("refused", {**base_lead, "route": {"kind": "status", "from": lead, "to": lead}}),
        ("refused", {**base_lead, "route": {"kind": "bus", "from": owner, "to": owner}}),
        ("refused", {**base_lead, "route": {"kind": "bus", "from": lead}}),
        ("refused", {**base_lead, "principal": owner}),
        ("refused", {**base_lead, "principal": ""}),
        ("refused", {**base_lead, "rights": {"paused": False}}),
        ("refused", {**base_lead, "rights": {"desk.track": False, "paused": False}}),
        ("held", {**base_lead, "rights": lead_rights(paused=True)}),
    ]
    valid_track_args = {
        "day": "2026-12-20",
        "mode": "daily",
        "cutoff_ms": now,
        "inputs": {},
        "body": {"cases": [case_entry("c1", "job", "Job 1", "ready", now + 1000)]},
    }
    for exp, c in bad_ctxs:
        sp = SyntheticPort(c)
        assert_shape(call_desk("track", valid_track_args, sp), exp)
        assert len(sp.commit_log) == 0

    # Lead addressed route (arbitrary route['to']) MUST succeed.
    addr_lead = SyntheticPort({
        **base_lead,
        "route": {"kind": "addressed", "from": lead, "to": "anyone"},
    })
    r_addr = assert_shape(call_desk("track", valid_track_args, addr_lead), "done")
    assert set(r_addr["outputs"].keys()) == {"cases", "obligation"}
    assert r_addr["outputs"]["obligation"] == {"due_ms": now + 1000, "ref": "c1"}

    # Owner auth matrix for open.
    bad_owner_ctxs = [
        ("refused", {**base_owner, "route": "owner"}),
        ("refused", {**base_owner, "route": {"kind": "bus", "from": owner, "to": owner}}),
        ("refused", {**base_owner, "route": {"kind": "addressed", "from": owner, "to": lead}}),
        ("refused", {**base_owner, "route": {"kind": "addressed", "from": lead, "to": owner}}),
        ("refused", {**base_owner, "principal": lead,
                     "route": {"kind": "addressed", "from": lead, "to": lead}}),
        ("refused", {**base_owner, "rights": owner_rights(allow_open=False)}),
        ("held", {**base_owner, "rights": owner_rights(paused=True)}),
    ]
    for exp, c in bad_owner_ctxs:
        sp = SyntheticPort(c)
        assert_shape(call_desk("open", {
            "day": "2026-12-20", "mode": "interactive", "cutoff_ms": now,
            "inputs": {"cases": {"ref": "c", "rev": "1"}, "applications": {"ref": "a", "rev": "1"}},
            "body": {"path": "/pages/job-applications/"},
        }, sp), exp, is_lead=False)

    # 2. Args & mode & body validation.
    sp = SyntheticPort(base_lead)
    for bad_args in (
        None,
        {**valid_track_args, "extra": 1},
        {**valid_track_args, "mode": "live"},
        {**valid_track_args, "mode": None},
        {**valid_track_args, "inputs": None},
        {**valid_track_args, "body": None},
        {**valid_track_args, "body": {"cases": []}},
        {**valid_track_args, "body": {"cases": [case_entry("c1", "job", "J", "ready", None)],
                                      "principal": owner}},
        {**valid_track_args, "body": {"cases": [
            {**case_entry("c1", "job", "J", "ready", None), "route": "lead"}
        ]}},
        {**valid_track_args, "body": {"cases": [
            case_entry("dup", "job", "J1", "ready", None),
            case_entry("dup", "job", "J2", "ready", None),
        ]}},
        {**valid_track_args, "body": {"cases": [
            case_entry("c1", "job", "J", "ready", True)
        ]}},
        {**valid_track_args, "body": {"cases": [
            case_entry("bad id!", "job", "J", "ready", None)
        ]}},
    ):
        assert_shape(call_desk("track", bad_args, sp), "refused")
    assert len(sp.commit_log) == 0

    # 3. Track obligation edge cases: past, exact now_ms, tie-break by id, equity, blocked.
    ob_entries = [
        case_entry("z-past", "grant", "Past", "ready", now - 1),
        case_entry("a-blocked", "grant", "Blocked", "blocked", now),
        case_entry("b-equity", "grant", "Equity", "ready", now, equity=True),
        case_entry("d-tie", "grant", "Tie D", "wait", now),
        case_entry("c-tie", "job", "Tie C", "need", now),
        case_entry("e-undated", "grant", "Undated", "ready", None, rolling=True),
    ]
    r_ob = assert_shape(call_desk("track", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {}, "body": {"cases": ob_entries},
    }, sp), "done")
    assert r_ob["outputs"]["obligation"] == {"due_ms": now, "ref": "c-tie"}
    assert_no_leaks(r_ob)

    # Track with no eligible obligation -> obligation key absent.
    sp_no_ob = SyntheticPort(base_lead)
    r_no_ob = assert_shape(call_desk("track", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {},
        "body": {"cases": [
            case_entry("eq1", "grant", "Eq", "ready", now + 50, equity=True),
            case_entry("bl1", "job", "Bl", "blocked", now + 50),
            case_entry("un1", "job", "Un", "ready", None),
        ]},
    }, sp_no_ob), "done")
    assert "obligation" not in r_no_ob["outputs"]

    # Track sent_event: unproved refuses whole call, proved marks sent and survives merge.
    cases_pin = r_ob["outputs"]["cases"]
    r_unproved = assert_shape(call_desk("track", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {"cases": cases_pin},
        "body": {"cases": [
            case_entry("c-tie", "job", "Tie C", "ready", now, sent_event="sent-missing"),
        ]},
    }, sp), "refused")
    assert_no_leaks(r_unproved)

    sp.proofs[("sent", "sent-ok-1")] = {"receipt": "rcpt-s1", "ref": "sent/1"}
    r_sent = assert_shape(call_desk("track", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {"cases": cases_pin},
        "body": {"cases": [
            case_entry("c-tie", "job", "Tie C Sent", "ready", now, sent_event="sent-ok-1"),
        ]},
    }, sp), "done")
    cases_pin = r_sent["outputs"]["cases"]

    # 4. File rules on prepare (metadata, attachments, alias_of, case mismatch, bad names, ceiling).
    good_file = {
        "name": "pack.pdf", "mime": "application/pdf", "size": 50,
        "inspected": True, "status": "active", "case": "c-tie",
        "metadata": {}, "attachments": [], "alias_of": None, "text": "FILE_BODY_SECRET",
    }
    bad_files = [
        {**good_file, "case": "other-case"},
        {**good_file, "mime": "text/html"},
        {**good_file, "size": 0},
        {**good_file, "size": 101},
        {**good_file, "inspected": False},
        {**good_file, "status": "archived"},
        {**good_file, "metadata": {"author": "FILE_META_SECRET"}},
        {**good_file, "attachments": ["extra.bin"]},
        {**good_file, "alias_of": "file/other"},
        {**good_file, "name": "../escape.pdf"},
        {**good_file, "name": "dir/file.pdf"},
        {**good_file, "name": "dir\\file.pdf"},
        {**good_file, "name": "a:b.pdf"},
        {**good_file, "name": "a..b.pdf"},
        {**good_file, "name": ".hidden.pdf"},
        {**good_file, "name": "~temp.pdf"},
        {**good_file, "name": "bad\nname.pdf"},
    ]
    commits_before = len(sp.commit_log)
    for idx, bf in enumerate(bad_files):
        fref = f"file/bad-{idx}"
        fpin = sp.put("file", fref, "frev-1", bf)
        assert_shape(call_desk("prepare", {
            "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
            "inputs": {"cases": cases_pin},
            "body": {"case": "c-tie", "file": fpin},
        }, sp), "refused")
    assert len(sp.commit_log) == commits_before

    # Held file gives held, stale file rev gives conflict, blocked case gives refused.
    assert_shape(call_desk("prepare", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {"cases": cases_pin},
        "body": {"case": "c-tie", "file": {"ref": "file/missing", "rev": "r1"}},
    }, sp), "held")
    ok_fpin = sp.put("file", "file/ok-1", "frev-1", good_file)
    assert_shape(call_desk("prepare", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {"cases": cases_pin},
        "body": {"case": "c-tie", "file": {"ref": "file/ok-1", "rev": "frev-old"}},
    }, sp), "conflict")
    assert_shape(call_desk("prepare", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {"cases": cases_pin},
        "body": {"case": "a-blocked", "file": ok_fpin},
    }, sp), "refused")

    # Prepare succeeds and persists across a subsequent track merge!
    r_prep = assert_shape(call_desk("prepare", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {"cases": cases_pin},
        "body": {"case": "c-tie", "file": ok_fpin},
    }, sp), "done")
    cases_pin = r_prep["outputs"]["cases"]

    r_merge = assert_shape(call_desk("track", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {"cases": cases_pin},
        "body": {"cases": [case_entry("c-tie", "job", "Tie C Merged", "ready", now)]},
    }, sp), "done")
    cases_pin = r_merge["outputs"]["cases"]

    # 5. Table with votes (id join only, title never joins, equity never recommended, wanted).
    votes_pin = sp.put("votes", "votes/1", "vrev-1", {
        "rows": [
            {
                "event_id": "v1", "keys": ["c-tie"], "title": "Tie C Merged",
                "level": "yes", "words": "VOTE_WORDS_SECRET", "note": "VOTE_NOTE_SECRET",
                "actor": owner, "at_ms": now - 10,
            },
            {
                "event_id": "v2", "keys": ["b-equity"], "title": "Equity",
                "level": "yes", "words": "VOTE_WORDS_SECRET", "note": "VOTE_NOTE_SECRET",
                "actor": owner, "at_ms": now - 9,
            },
            {
                "event_id": "v3", "keys": [], "title": "Tie D",
                "level": "yes", "words": "VOTE_WORDS_SECRET", "note": "VOTE_NOTE_SECRET",
                "actor": owner, "at_ms": now - 8,
            },
            {
                "event_id": "v4", "keys": ["no-such-case"], "title": "No Case No",
                "level": "no", "words": "VOTE_WORDS_SECRET", "note": "VOTE_NOTE_SECRET",
                "actor": owner, "at_ms": now - 7,
            },
        ]
    })
    r_prev_tbl = assert_shape(call_desk("table", {
        "day": "2026-12-20", "mode": "preview", "cutoff_ms": now,
        "inputs": {"cases": cases_pin, "votes": votes_pin},
        "body": {},
    }, sp), "done")
    assert r_prev_tbl["outputs"] == {} and type(r_prev_tbl["data"]) is dict
    view = r_prev_tbl["data"]
    assert_no_leaks(view)
    assert set(view.keys()) == {"path", "cases", "jobs", "grants", "wanted"}
    assert view["path"] == "/pages/job-applications/"
    assert view["cases"] == cases_pin
    assert view["wanted"] == [{"event_id": "v3", "title": "Tie D"}]

    by_id = {r["id"]: r for r in view["jobs"] + view["grants"]}
    assert by_id["c-tie"]["sent"] is True
    assert by_id["c-tie"]["recommended"] is True
    assert by_id["c-tie"]["actionable"] is True
    assert by_id["c-tie"]["file"] == {
        "ref": "file/ok-1", "rev": "frev-1", "name": "pack.pdf",
        "mime": "application/pdf", "size": 50,
    }
    assert by_id["c-tie"]["votes"] == [{"event_id": "v1", "level": "yes"}]
    assert by_id["b-equity"]["actionable"] is False
    assert by_id["b-equity"]["recommended"] is False
    assert by_id["b-equity"]["votes"] == [{"event_id": "v2", "level": "yes"}]
    assert by_id["d-tie"]["votes"] == []  # title match v3 must NOT join!
    for row in view["jobs"] + view["grants"]:
        for pk in PRIVATE_CASE_KEYS:
            assert pk not in row, row

    # Commit table, test open page & copy & denials.
    r_tbl = assert_shape(call_desk("table", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {"cases": cases_pin, "votes": votes_pin},
        "body": {},
    }, sp), "done")
    apps_pin = r_tbl["outputs"]["applications"]

    owner_sp = SyntheticPort(base_owner)
    owner_sp.store = sp.store
    r_page = assert_shape(call_desk("open", {
        "day": "2026-12-20", "mode": "interactive", "cutoff_ms": now,
        "inputs": {"cases": cases_pin, "applications": apps_pin},
        "body": {"path": "/pages/job-applications/"},
    }, owner_sp), "done", is_lead=False)
    assert r_page["data"] == view
    assert_no_leaks(r_page)

    r_copy = assert_shape(call_desk("open", {
        "day": "2026-12-20", "mode": "interactive", "cutoff_ms": now,
        "inputs": {"cases": cases_pin, "applications": apps_pin},
        "body": {"path": "/pages/job-applications/", "case": "c-tie", "file": ok_fpin},
    }, owner_sp), "done", is_lead=False)
    assert r_copy["data"] == {
        "case": "c-tie", "ref": "file/ok-1", "rev": "frev-1",
        "name": "pack.pdf", "mime": "application/pdf", "size": 50, "text": "FILE_BODY_SECRET",
    }
    assert_no_leaks(r_copy, allow_file_text=True)

    # Open denials: bad path, javascript:, extra key, wrong case, wrong rev, missing inputs.
    for bad_body in (
        {"path": "/pages/other/"},
        {"path": "javascript:alert(1)"},
        {"path": "https://example.test/pages/job-applications/"},
        {"path": "/pages/job-applications/", "action": "download"},
        {"path": "/pages/job-applications/", "case": "c-tie", "file": ok_fpin, "part": "meta"},
        {"path": "/pages/job-applications/", "case": "d-tie", "file": ok_fpin},
        {"path": "/pages/job-applications/", "case": "c-tie",
         "file": {"ref": "file/ok-1", "rev": "frev-wrong"}},
    ):
        assert_shape(call_desk("open", {
            "day": "2026-12-20", "mode": "interactive", "cutoff_ms": now,
            "inputs": {"cases": cases_pin, "applications": apps_pin},
            "body": bad_body,
        }, owner_sp), "refused", is_lead=False)

    # Open requires both cases and applications inputs.
    assert_shape(call_desk("open", {
        "day": "2026-12-20", "mode": "interactive", "cutoff_ms": now,
        "inputs": {"applications": apps_pin},
        "body": {"path": "/pages/job-applications/"},
    }, owner_sp), "refused", is_lead=False)

    # 6. Handoff: ready/need/wait allowed, blocked/unknown/bad-action/extra-key refused.
    r_ho_prev = assert_shape(call_desk("handoff", {
        "day": "2026-12-20", "mode": "preview", "cutoff_ms": now,
        "inputs": {"cases": cases_pin},
        "body": {"case": "d-tie", "action": "ask_owner"},
    }, sp), "done")
    assert r_ho_prev["outputs"] == {} and type(r_ho_prev["data"]) is dict
    assert len(sp.handoff_log) == 0

    for bad_ho in (
        {"case": "a-blocked", "action": "ask_owner"},
        {"case": "missing", "action": "ask_owner"},
        {"case": "d-tie", "action": "send_email"},
        {"case": "d-tie", "action": "ask_owner", "text": "extra"},
    ):
        assert_shape(call_desk("handoff", {
            "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
            "inputs": {"cases": cases_pin},
            "body": bad_ho,
        }, sp), "refused")
    assert len(sp.handoff_log) == 0

    r_ho = assert_shape(call_desk("handoff", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {"cases": cases_pin},
        "body": {"case": "d-tie", "action": "ask_owner"},
    }, sp), "done")
    assert len(sp.handoff_log) == 1
    ho_kind, ho_ev, ho_bind = sp.handoff_log[0]
    assert ho_kind == "owner" and ho_ev == "ev-ho-1"
    assert ho_bind == {"action": "ask_owner", "case": "d-tie", "cases": cases_pin}
    assert_no_leaks(r_ho)
    assert_no_leaks(ho_bind)

    # Handoff propagates conflict/held/refused from port.
    for st in ("held", "refused", "conflict"):
        sp.force_handoff_status = st
        assert_shape(call_desk("handoff", {
            "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
            "inputs": {"cases": cases_pin},
            "body": {"case": "d-tie", "action": "ask_owner"},
        }, sp), st)
    sp.force_handoff_status = None

    # Handoff does NOT mark case sent in next table view.
    r_tbl2 = assert_shape(call_desk("table", {
        "day": "2026-12-20", "mode": "preview", "cutoff_ms": now,
        "inputs": {"cases": cases_pin},
        "body": {},
    }, sp), "done")
    by_id2 = {r["id"]: r for r in r_tbl2["data"]["jobs"] + r_tbl2["data"]["grants"]}
    assert by_id2["d-tie"]["sent"] is False

    # 7. Broken port never raises out of run().
    broken = SyntheticPort(base_lead)
    broken.raise_on_context = True
    assert_shape(call_desk("track", valid_track_args, broken), "held")
    broken.raise_on_context = False
    broken.raise_on_commit = True
    assert_shape(call_desk("track", valid_track_args, broken), "unknown")


phase = cfg["phase"]
now = 1_700_000_000_000
lead_client = VaultClient(
    cfg["program"], cfg["seats_door"], cfg["place"], cfg["lead_id"], cfg["lead_folder"],
)
owner_client = VaultClient(
    cfg["program"], cfg["owner_door"], cfg["place"], cfg["owner_id"], None,
)
lead_ctx = make_ctx(
    cfg["vault_id"], cfg["place"], cfg["room"], cfg["lead_id"], cfg["lead_id"],
    {"kind": "bus", "from": cfg["lead_id"], "to": cfg["owner_id"]},
    lead_rights(), now_ms=now, limits={"file_max_bytes": 1024}, event_id="ev-vault-ho-1",
)
owner_ctx = make_ctx(
    cfg["vault_id"], cfg["place"], cfg["room"], cfg["lead_id"], cfg["owner_id"],
    {"kind": "addressed", "from": cfg["owner_id"], "to": cfg["owner_id"]},
    owner_rights(), now_ms=now, limits={"file_max_bytes": 1024}, event_id="ev-vault-open-1",
)
lead_port = HomePort(lead_client, lead_ctx, cfg["room"], cfg["owner_id"], cfg["file_meta"])
owner_port = HomePort(owner_client, owner_ctx, cfg["room"], cfg["owner_id"], cfg["file_meta"])

if phase == "setup_and_core":
    check_static_and_isolated()
    test_synthetic_contract()

    # Live vault end-to-end lifecycle.
    cases_body = {
        "cases": [
            case_entry("job-ready", "job", "Staff Rust", "ready", now + 2 * 86_400_000),
            case_entry("job-wait", "contract", "Audit Contract", "wait", now + 5 * 86_400_000),
            case_entry("grant-soon", "grant", "Seed Grant", "ready", now + 86_400_000),
            case_entry("grant-later", "grant", "Research Grant", "need", now + 9 * 86_400_000),
            case_entry("grant-roll", "grant", "Rolling Fund", "ready", None, rolling=True),
            case_entry("grant-eq", "grant", "Accelerator", "ready", now + 1000, equity=True),
            case_entry("job-blocked", "job", "Blocked Role", "blocked", now + 500),
        ]
    }
    r1 = assert_shape(call_desk("track", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {}, "body": cases_body,
    }, lead_port), "done")
    cases_pin = r1["outputs"]["cases"]
    assert r1["outputs"]["obligation"] == {"due_ms": now + 86_400_000, "ref": "grant-soon"}

    # Prepare live vault artifacts (PDF, txt, md), reject bad mime/uninspected/oversize/empty.
    pdf_read = owner_port.read("file", cfg["pdf_ref"])
    txt_read = owner_port.read("file", cfg["txt_ref"])
    md_read = owner_port.read("file", cfg["md_ref"])
    pdf_pin = {"ref": pdf_read["ref"], "rev": pdf_read["rev"]}
    txt_pin = {"ref": txt_read["ref"], "rev": txt_read["rev"]}
    md_pin = {"ref": md_read["ref"], "rev": md_read["rev"]}

    for bad_ref in (
        cfg["bad_mime_ref"], cfg["uninspected_ref"], cfg["oversize_ref"], cfg["empty_ref"],
    ):
        br = owner_port.read("file", bad_ref)
        assert_shape(call_desk("prepare", {
            "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
            "inputs": {"cases": cases_pin},
            "body": {"case": "job-ready", "file": {"ref": br["ref"], "rev": br["rev"]}},
        }, lead_port), "refused")

    for cid, fpin in (("job-ready", pdf_pin), ("job-wait", txt_pin), ("grant-later", md_pin)):
        rp = assert_shape(call_desk("prepare", {
            "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
            "inputs": {"cases": cases_pin},
            "body": {"case": cid, "file": fpin},
        }, lead_port), "done")
        cases_pin = rp["outputs"]["cases"]

    rt = assert_shape(call_desk("table", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {"cases": cases_pin}, "body": {},
    }, lead_port), "done")
    apps_pin = rt["outputs"]["applications"]

    # Owner opens page and verifies exact ordering (stage, dated before undated, deadline, id).
    op_page = assert_shape(call_desk("open", {
        "day": "2026-12-20", "mode": "interactive", "cutoff_ms": now,
        "inputs": {"cases": cases_pin, "applications": apps_pin},
        "body": {"path": "/pages/job-applications/"},
    }, owner_port), "done", is_lead=False)
    job_ids = [r["id"] for r in op_page["data"]["jobs"]]
    grant_ids = [r["id"] for r in op_page["data"]["grants"]]
    assert job_ids == ["job-ready", "job-wait", "job-blocked"], job_ids
    assert grant_ids == ["grant-eq", "grant-soon", "grant-roll", "grant-later"], grant_ids

    # Owner opens live PDF copy.
    op_pdf = assert_shape(call_desk("open", {
        "day": "2026-12-20", "mode": "interactive", "cutoff_ms": now,
        "inputs": {"cases": cases_pin, "applications": apps_pin},
        "body": {"path": "/pages/job-applications/", "case": "job-ready", "file": pdf_pin},
    }, owner_port), "done", is_lead=False)
    assert op_pdf["data"]["name"] == "resume.pdf" and op_pdf["data"]["rev"] == pdf_pin["rev"]

    # Lead hands off to Owner via live talk room.
    rh = assert_shape(call_desk("handoff", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {"cases": cases_pin},
        "body": {"case": "job-ready", "action": "ask_owner"},
    }, lead_port), "done")
    assert len(lead_port.handoff_log) == 1
    ask_turn = lead_port.handoff_log[0][3]
    assert rh["outputs"]["handoff"]["receipt"] == ask_turn

    print(json.dumps({
        "ask_turn": ask_turn,
        "cases_pin": cases_pin,
        "apps_pin": apps_pin,
        "pdf_v1_pin": pdf_pin,
        "md_pin": md_pin,
        "txt_v1_pin": txt_pin,
    }))

elif phase == "stale_and_archive":
    cases_pin = cfg["cases_pin"]
    apps_pin = cfg["apps_pin"]
    pdf_v1_pin = cfg["pdf_v1_pin"]
    md_pin = cfg["md_pin"]
    txt_v1_pin = cfg["txt_v1_pin"]

    # Stale PDF v1 download pin must be refused after live v2 upload via port.read('file', ...).
    reads_before = len(owner_port.read_log)
    assert_shape(call_desk("open", {
        "day": "2026-12-20", "mode": "interactive", "cutoff_ms": now,
        "inputs": {"cases": cases_pin, "applications": apps_pin},
        "body": {"path": "/pages/job-applications/", "case": "job-ready", "file": pdf_v1_pin},
    }, owner_port), "refused", is_lead=False)
    assert ("file", pdf_v1_pin["ref"]) in owner_port.read_log[reads_before:]

    # Archived txt v1 must be refused on open.
    assert_shape(call_desk("open", {
        "day": "2026-12-20", "mode": "interactive", "cutoff_ms": now,
        "inputs": {"cases": cases_pin, "applications": apps_pin},
        "body": {"path": "/pages/job-applications/", "case": "job-wait", "file": txt_v1_pin},
    }, owner_port), "refused", is_lead=False)

    # Unchanged active md file still opens cleanly.
    ok_md = assert_shape(call_desk("open", {
        "day": "2026-12-20", "mode": "interactive", "cutoff_ms": now,
        "inputs": {"cases": cases_pin, "applications": apps_pin},
        "body": {"path": "/pages/job-applications/", "case": "grant-later", "file": md_pin},
    }, owner_port), "done", is_lead=False)
    assert ok_md["data"]["name"] == "cover.md" and ok_md["data"]["rev"] == md_pin["rev"]

    # Next table run drops stale/archived file pins to None while keeping active md.
    rt2 = assert_shape(call_desk("table", {
        "day": "2026-12-20", "mode": "preview", "cutoff_ms": now,
        "inputs": {"cases": cases_pin}, "body": {},
    }, lead_port), "done")
    rows2 = {r["id"]: r for r in rt2["data"]["jobs"] + rt2["data"]["grants"]}
    assert rows2["job-ready"]["file"] is None
    assert rows2["job-wait"]["file"] is None
    assert rows2["grant-later"]["file"]["rev"] == md_pin["rev"]
    assert rows2["job-ready"]["sent"] is False

    print(json.dumps({"stale_and_archive": "ok"}))

elif phase == "revoked_lead":
    res = assert_shape(call_desk("track", {
        "day": "2026-12-20", "mode": "daily", "cutoff_ms": now,
        "inputs": {},
        "body": {"cases": [case_entry("after-revoke", "job", "Should Fail", "ready", None)]},
    }, lead_port), "refused")
    print(json.dumps({"revoked_status": res["status"]}))
"##;

struct Home {
    machine: Machine,
    program: PathBuf,
    host: Child,
    seats: PathBuf,
    place: Value,
    status: Value,
    room: Value,
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

struct Seat {
    id: Value,
    folder: PathBuf,
}

impl Home {
    fn start() -> Self {
        let program = std::env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into());
        let machine = Machine::new();
        let made = output_of(
            Command::new(&program)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "owner-a"]),
        );
        assert!(made.status.success(), "{made:?}");
        let seats = machine.folder().join("seats");
        let owner = door::door_in(&machine.keys());
        let host = Command::new(&program)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut home = Home {
            machine,
            program,
            host,
            seats,
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
            status: Value::Null,
            room: Value::Null,
        };
        let start = Instant::now();
        while UnixStream::connect(&home.seats).is_err() || UnixStream::connect(&owner).is_err() {
            assert!(home.host.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        for pack in ["notes", "artifacts", "talk"] {
            let installed = output_of(
                Command::new(&home.program)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, &owner),
            );
            assert!(installed.status.success(), "install {pack}: {installed:?}");
        }
        home.status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        home.room = home.owner("scope.make_room", Value::Null);
        home
    }

    fn owner_door(&self) -> PathBuf {
        door::door_in(&self.machine.keys())
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let socket = self.owner_door();
        let params = json!({
            "verb": verb,
            "args": args,
            "place": self.place,
            "call": format!("{verb} {:?}", Instant::now()),
        });
        let call = || door::ask(&socket, "call", &params).unwrap();
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = self.owner("checkin.open_asks", Value::Null);
            let [ask] = asks.as_array().unwrap().as_slice() else {
                panic!("{asks}")
            };
            self.owner(
                "checkin.answer",
                json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                }),
            );
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(100));
                reply = call();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn enrol(&self, label: &str, reach: &Value, join_room: bool) -> Seat {
        let invite = self.owner(
            "people.invite",
            json!({
                "kind": "Agent",
                "label": label,
                "lasts": 86_400_000,
                "by_link": false,
                "asks_account": false,
            }),
        );
        let id = invite["person"].clone();
        self.owner("people.accept", json!({"invitation": invite["invitation"]}));
        self.owner(
            "grant.give_role",
            json!({
                "holder": {"kind": "Person", "id": id},
                "role": "member",
                "reach": {"At": reach},
            }),
        );
        self.owner(
            "machine.name_agent",
            json!({
                "agent": id,
                "machine": self.status["machine"],
                "moved_from": null,
            }),
        );
        let folder = self.machine.folder().join(label);
        let args = OwnKey::make(&folder).unwrap().enrol_args(
            serde_json::from_value(self.status["vault"].clone()).unwrap(),
            serde_json::from_value(id.clone()).unwrap(),
        );
        self.owner("people.enrol_key", json!(args));
        if join_room {
            self.owner(
                "scope.add_to_room",
                json!({
                    "room": self.room,
                    "who": id,
                    "history": "Full",
                    "role": null,
                }),
            );
        }
        Seat { id, folder }
    }

    fn upload(&self, file: Option<Id>, name: &str, mime: &str, bytes: &[u8]) -> Uploaded {
        let args = Upload {
            file,
            name: name.into(),
            media_type: mime.into(),
            bytes: bytes.to_vec(),
            fork_from: None,
            made_from: None,
        };
        let out = self.owner("artifacts.upload", serde_json::to_value(&args).unwrap());
        serde_json::from_value(out).unwrap()
    }

    fn archive_version(&self, file: Id, version: u64) {
        let args = FileVersion { file, version };
        self.owner(
            "artifacts.version.archive",
            serde_json::to_value(&args).unwrap(),
        );
    }

    fn run_driver(&self, payload: &Value) -> Value {
        let mut child = Command::new("python3")
            .args(["-I", "-c", DRIVER])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn python3");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&serde_json::to_vec(payload).unwrap())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "driver failed:\nstderr: {stderr}\nstdout: {stdout}"
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

fn file_meta_entry(up: &Uploaded, case_id: &str, inspected: bool, text: &str) -> Value {
    json!({
        "key": pack_artifacts::file_key(up.file),
        "case": case_id,
        "inspected": inspected,
        "metadata": {},
        "attachments": [],
        "alias_of": Value::Null,
        "text": text,
    })
}

#[test]
fn jg_desk_private_packs_and_grant_followup() {
    let mut home = Home::start();
    let lead = home.enrol("jg-lead", &home.place, true);
    let owner_id = home.status["first_person"].clone();
    let vault_id = home.status["vault"].clone();

    let pdf = home.upload(
        None,
        "resume.pdf",
        "application/pdf",
        b"%PDF-1.4 resume v1\n",
    );
    let md = home.upload(None, "cover.md", "text/markdown", b"# Cover\nDraft only.\n");
    let txt = home.upload(None, "budget.txt", "text/plain", b"Budget notes\n");
    let bad_mime = home.upload(None, "page.html", "text/html", b"<html>nope</html>");
    let uninspected = home.upload(None, "raw.pdf", "application/pdf", b"%PDF-1.4 raw");
    let oversize = home.upload(None, "big.txt", "text/plain", &[b'x'; 2048]);
    let empty = home.upload(None, "empty.txt", "text/plain", b"");

    let pdf_ref = format!("file/{}", pdf.file.to_hex());
    let md_ref = format!("file/{}", md.file.to_hex());
    let txt_ref = format!("file/{}", txt.file.to_hex());
    let bad_mime_ref = format!("file/{}", bad_mime.file.to_hex());
    let uninspected_ref = format!("file/{}", uninspected.file.to_hex());
    let oversize_ref = format!("file/{}", oversize.file.to_hex());
    let empty_ref = format!("file/{}", empty.file.to_hex());

    let mut file_meta = serde_json::Map::new();
    file_meta.insert(
        pdf_ref.clone(),
        file_meta_entry(&pdf, "job-ready", true, "resume v1 text"),
    );
    file_meta.insert(
        md_ref.clone(),
        file_meta_entry(&md, "grant-later", true, "# Cover\nDraft only."),
    );
    file_meta.insert(
        txt_ref.clone(),
        file_meta_entry(&txt, "job-wait", true, "Budget notes"),
    );
    file_meta.insert(
        bad_mime_ref.clone(),
        file_meta_entry(&bad_mime, "job-ready", true, "<html>nope</html>"),
    );
    file_meta.insert(
        uninspected_ref.clone(),
        file_meta_entry(&uninspected, "job-ready", false, "raw pdf"),
    );
    file_meta.insert(
        oversize_ref.clone(),
        file_meta_entry(&oversize, "job-ready", true, "oversize"),
    );
    file_meta.insert(
        empty_ref.clone(),
        file_meta_entry(&empty, "job-ready", true, ""),
    );

    let desk_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/house/jobs_grants/desk.py");
    let base_cfg = json!({
        "desk_path": desk_path,
        "program": home.program,
        "seats_door": home.seats,
        "owner_door": home.owner_door(),
        "vault_id": vault_id,
        "place": home.place,
        "room": home.room,
        "lead_id": lead.id,
        "lead_folder": lead.folder,
        "owner_id": owner_id,
        "file_meta": file_meta,
        "pdf_ref": pdf_ref,
        "md_ref": md_ref,
        "txt_ref": txt_ref,
        "bad_mime_ref": bad_mime_ref,
        "uninspected_ref": uninspected_ref,
        "oversize_ref": oversize_ref,
        "empty_ref": empty_ref,
    });

    // Phase 1: full contract, auth matrix, file safety, votes, grants, owner reads, handoff.
    let mut p1 = base_cfg.clone();
    p1["phase"] = json!("setup_and_core");
    let res1 = home.run_driver(&p1);

    // Verify Owner received the handoff ask in the live vault via talk.read.asks.
    let asks = home.owner("talk.read.asks", Value::Null);
    let ask_turns: Vec<&str> = asks["asks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["turn"].as_str())
        .collect();
    let expected_turn = res1["ask_turn"].as_str().unwrap();
    assert!(
        ask_turns.contains(&expected_turn),
        "owner must receive handoff ask turn {expected_turn}: {asks}"
    );

    // Phase 2: bump PDF to v2 and archive txt v1 in live vault; open must refuse stale/archived.
    let pdf_v2 = home.upload(
        Some(pdf.file),
        "resume.pdf",
        "application/pdf",
        b"%PDF-1.4 resume v2 updated\n",
    );
    assert_eq!(pdf_v2.version, 2);
    home.archive_version(txt.file, txt.version);

    let mut p2 = base_cfg.clone();
    p2["phase"] = json!("stale_and_archive");
    p2["cases_pin"] = res1["cases_pin"].clone();
    p2["apps_pin"] = res1["apps_pin"].clone();
    p2["pdf_v1_pin"] = res1["pdf_v1_pin"].clone();
    p2["md_pin"] = res1["md_pin"].clone();
    p2["txt_v1_pin"] = res1["txt_v1_pin"].clone();
    home.run_driver(&p2);

    // Phase 3: revoking lead seat's vault grant causes desk writes to be refused.
    let grants = home.owner("grant.show", Value::Null);
    let lead_grant = grants["grants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pair| pair[0]["holder"]["id"] == lead.id)
        .unwrap();
    home.owner("grant.take_back", json!({"grant": lead_grant[0]["id"]}));

    let mut p3 = base_cfg.clone();
    p3["phase"] = json!("revoked_lead");
    let res3 = home.run_driver(&p3);
    assert_eq!(res3["revoked_status"], "refused");

    // Verify zero artifacts were published (no artifacts.pointer rows in persisted vault).
    let _ = home.host.kill();
    let _ = home.host.wait();
    for (key, row) in home.machine.stored_rows() {
        assert!(
            !matches!(
                row.kind.as_str(),
                "artifacts.pointer" | "artifacts.pointer_tree"
            ),
            "desk must never publish artifacts: {key:?}"
        );
    }
}

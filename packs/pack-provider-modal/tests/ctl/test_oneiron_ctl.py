"""The control app against a stand-in for Modal: the volume cap, what is held, whose a volume is, and what a read does.

Run it alone with `python3 -I test_oneiron_ctl.py`; the gate tests of the pack run it too. It needs bash and coreutils,
and neither the package `modal` nor a network.
"""
import importlib.util
import subprocess
import sys
import tempfile
import types
import unittest
from datetime import datetime, timedelta, timezone
from decimal import Decimal
from pathlib import Path

sys.dont_write_bytecode = True
APP = Path(__file__).resolve().parents[2] / "ctl" / "oneiron_ctl.py"
T, MARGIN = 1 << 40, 1 << 34
NAME = "oneiron-scratch-v1"


class Error(Exception):
    pass


class NotFoundError(Error):
    pass


class AlreadyExistsError(Error):
    pass


class ResourceExhaustedError(Error):
    pass


class InvalidError(Error):
    pass


class Dict(dict):
    def put(self, key, value, skip_if_exists=False):
        if skip_if_exists and key in self:
            return False
        self[key] = value
        return True


class Far:
    """What stands at Modal, and every call that changes something there, in order."""

    def __init__(self):
        self.volumes, self.sandboxes, self.calls, self.made = {}, {}, [], 0
        self.processes, self.fails = {}, {}

    def new(self, prefix):
        self.made += 1
        return f"{prefix}-{self.made}"

    def call(self, name, *what):
        self.calls.append((name, *what))
        if name in self.fails:
            raise self.fails.pop(name)

    def volume(self, name, size=0):
        one = Volume(self, self.new("vo"), name)
        one.size = size
        self.volumes[one.object_id] = one
        return one


class Volume:
    def __init__(self, far, object_id, name):
        self.far, self.object_id, self.name, self.size, self.unread = far, object_id, name, 0, None

    def info(self):
        return types.SimpleNamespace(created_at=datetime(2027, 1, 1, tzinfo=timezone.utc))

    def iterdir(self, _path, recursive):
        assert recursive
        if self.unread:
            raise self.unread
        yield types.SimpleNamespace(size=self.size, mtime=1_798_761_600)

    def _instance_delete(self):
        self.far.call("delete volume", self.object_id)
        del self.far.volumes[self.object_id]


class Sandbox:
    def __init__(self, far, name, asked, command):
        self.far, self.object_id, self.name, self.asked, self.command = far, far.new("sb"), name, asked, command
        self.state = "running"

    def get_tags(self):
        return self.asked["tags"]

    def status(self):
        return types.SimpleNamespace(
            state=types.SimpleNamespace(value=self.state), termination_reason_name="timeout",
            since=datetime(2027, 1, 2, tzinfo=timezone.utc))

    def terminate(self):
        self.far.call("terminate", self.object_id)
        self.state = "terminated"

    def exec(self, *command, **more):
        self.far.call("exec", command)
        one = Process(self.far.new("ex"))
        self.far.processes[one.object_id] = one
        return one

    @property
    def processes(self):
        def get(one, text):
            assert text is False
            if one not in self.far.processes:
                raise NotFoundError()
            return self.far.processes[one]
        return types.SimpleNamespace(get=get)


class Process:
    def __init__(self, object_id):
        self.object_id, self.code, self.chunks = object_id, None, []
        self.stderr = types.SimpleNamespace(read=lambda: b"1000\n1412\n")

    def poll(self):
        return self.code

    @property
    def stdout(self):
        assert self.code is not None, "a read of a command that still runs would wait for it"
        return iter(self.chunks)


def stand_in(far):
    """The part of the package `modal` that the app uses."""
    modal = types.ModuleType("modal")

    class Anything:
        def __getattr__(self, _name):
            return lambda *_a, **_k: Anything()

        def __call__(self, work):
            return work

    def named(things, name):
        found = [one for one in things.values() if one.name == name]
        if not found:
            raise NotFoundError()
        return found[-1]

    def create_volume(name):
        far.call("create volume", name)
        if any(one.name == name for one in far.volumes.values()):
            raise AlreadyExistsError()
        far.volume(name)

    def create_sandbox(*command, name, **asked):
        far.call("create sandbox", name)
        one = Sandbox(far, name, asked, command)
        far.sandboxes[one.object_id] = one
        return one

    def by_id(things, one):
        if one not in things:
            raise NotFoundError()
        return things[one]

    modal.App = lambda _name: types.SimpleNamespace(function=lambda **_k: (lambda work: work))
    modal.asgi_app = lambda **_k: (lambda work: work)
    modal.Image = modal.Secret = Anything()
    modal.Dict = types.SimpleNamespace(from_name=lambda _name, create_if_missing: Dict())
    modal.exception = types.SimpleNamespace(
        Error=Error, NotFoundError=NotFoundError, AlreadyExistsError=AlreadyExistsError,
        ResourceExhaustedError=ResourceExhaustedError, InvalidError=InvalidError)
    modal.Volume = types.SimpleNamespace(
        objects=types.SimpleNamespace(create=create_volume, list=lambda: list(far.volumes.values())),
        from_name=lambda name: types.SimpleNamespace(hydrate=lambda: named(far.volumes, name)),
        from_id=lambda one: by_id(far.volumes, one))
    modal.Sandbox = types.SimpleNamespace(
        create=create_sandbox, from_id=lambda one: by_id(far.sandboxes, one),
        from_name=lambda _app, name, include_terminated: named(far.sandboxes, name),
        list=lambda: [one for one in far.sandboxes.values() if one.state != "terminated"])
    billing = types.SimpleNamespace(
        report=lambda **_k: [types.SimpleNamespace(tags={"oneiron-lease": "l1"}, cost=Decimal("0.25"))],
        summary=lambda: types.SimpleNamespace(metered_cost=Decimal(1), billed_cost=Decimal(0)))
    space = types.SimpleNamespace(billing=billing, hydrate=lambda: types.SimpleNamespace(name="ws-a"))
    modal.Workspace = types.SimpleNamespace(from_context=lambda: space)
    return modal


class Case(unittest.TestCase):
    def setUp(self):
        self.far = Far()
        sys.modules["modal"] = stand_in(self.far)
        spec = importlib.util.spec_from_file_location("oneiron_ctl", APP)
        self.ctl = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.ctl)
        self.at = datetime(2027, 1, 2, 12, tzinfo=timezone.utc)
        self.ctl.now = lambda: self.at
        self.ctl.source_digest = lambda: "blake3:ours"

    def asked(self, key="l1", name=NAME, growth=1 << 30, **more):
        volumes = [{"name": name, "path": "/scratch", "create": True, "growth_bytes": growth}] if name else []
        return {
            "expected_ctl_digest": "blake3:ours", "key": key, "vault": "v1", "image": "", "cpu": 2, "memory_mib": 1024,
            "gpu": None, "timeout_s": 60, "idle_timeout_s": 60, "accept_by": "2027-01-02T12:10:00.000Z",
            "volumes": volumes, "owner_cap_bytes": T, "margin_bytes": MARGIN, "pending_bytes": {},
            "block_network": True, "cidr_allowlist": None, **more,
        }

    def refused(self, status, word, work, *args):
        with self.assertRaises(self.ctl.Refused) as heard:
            work(*args)
        self.assertEqual((heard.exception.status, heard.exception.body["error"]), (status, word))

    def count(self, name):
        return sum(call[0] == name for call in self.far.calls)

    def held(self):
        return {key[2:]: row["bytes"] for key, row in self.ctl.kept.items() if key.startswith("p:")}


class Cap(Case):
    def test_the_sum_is_strict_to_the_byte(self):
        check = self.ctl.check_cap
        one = {"size_bytes": 0, "max_bytes": 0}
        for total, fits in ((T - MARGIN - 1, True), (T - MARGIN, False), (T, False)):
            for volumes, pending, growth in (
                ([{**one, "size_bytes": total}], {}, 0),
                ([{**one, "max_bytes": total}], {}, 0),
                ([one], {"a": total - 7}, 7),
                ([{"size_bytes": 3, "max_bytes": 9}, {"size_bytes": 8, "max_bytes": 1}], {"a": 4}, total - 21),
            ):
                if fits:
                    check(volumes, pending, growth, MARGIN, T)
                    check(volumes, pending, growth, MARGIN, 1 << 63)
                else:
                    self.refused(409, "volume_cap", check, volumes, pending, growth, MARGIN, 1 << 63)
        check([], {}, 99, 0, 100)
        self.refused(409, "volume_cap", check, [], {}, 100, 0, 100)
        self.refused(409, "volumes_unread", check, [{"size_bytes": None, "max_bytes": 0}], {}, 1, 0, T)

    def test_a_create_is_refused_at_the_cap_and_holds_nothing_then(self):
        growth = 1 << 30
        for stands, fits in ((T - MARGIN - growth - 1, True), (T - MARGIN - growth, False), (T, False)):
            self.setUp()
            self.far.volume("model-cache", stands)
            if fits:
                made = self.ctl.create(self.asked())
                self.assertEqual(list(made["volumes"]), [NAME])
            else:
                self.refused(409, "volume_cap", self.ctl.create, self.asked())
                self.assertEqual(self.far.calls, [])
                # The refusal of a key is final, whatever is free later.
                self.far.volumes.clear()
                self.refused(409, "volume_cap", self.ctl.create, self.asked())
            self.assertEqual(self.held(), {})

    def test_the_owners_cap_and_what_the_vault_waits_for_count(self):
        self.refused(409, "volume_cap", self.ctl.create, self.asked(owner_cap_bytes=MARGIN + (1 << 30)))
        rest = T - MARGIN - (1 << 30)
        self.refused(409, "volume_cap", self.ctl.create, self.asked("l2", pending_bytes={"oneiron-scratch-v2": rest}))
        self.ctl.create(self.asked("l3", pending_bytes={"oneiron-scratch-v2": rest - 1}))
        # A name that stands confirmed here is counted as it stands, and not a second time.
        self.ctl.create(self.asked("l4", "oneiron-scratch-v4", pending_bytes={NAME: rest - 1}))

    def test_what_is_held_goes_only_on_a_proof(self):
        self.far.fails["create volume"] = TimeoutError()
        with self.assertRaises(TimeoutError):
            self.ctl.create(self.asked(growth=T // 2))
        self.assertEqual(self.held(), {NAME: T // 2})
        self.at += timedelta(days=30)
        later = {"accept_by": "2027-03-02T12:10:00.000Z"}
        self.refused(409, "volume_cap", self.ctl.create, self.asked("l2", "oneiron-scratch-v2", T // 2, **later))
        self.assertEqual(self.ctl.meter(self.at)["pending_bytes"], {NAME: T // 2})
        # Another create for the same volume waits for the first one's end.
        self.refused(409, "volume_exists", self.ctl.create, self.asked("l3", **later))
        self.assertEqual(self.held(), {NAME: T // 2})
        # One of the name stands and nobody confirmed that it is ours: both count.
        self.far.volume(NAME, 5)
        self.assertEqual(self.ctl.pending_seen(self.ctl.volumes_seen(float("inf"))), {NAME: T // 2})
        self.far.volumes.clear()
        # Proved: its box ended, and no volume has the name.
        row = self.ctl.kept["s:l1"]
        self.ctl.kept["s:l1"] = {**row, "ended": {"state": "terminated"}}
        self.assertEqual(self.ctl.meter(self.at)["pending_bytes"], {})

    def test_a_size_that_is_not_read_now_is_no_size(self):
        one = self.far.volume("model-cache", 10)
        first = self.ctl.meter(self.at)
        self.assertTrue(first["whole"])
        self.assertEqual(first["volumes"][0]["size_bytes"], 10)
        one.unread = Error("no answer")
        # Within the hour the meter shows what it read; a create never counts on that.
        self.assertTrue(self.ctl.meter(self.at)["whole"])
        self.refused(409, "volumes_unread", self.ctl.create, self.asked())
        self.at += timedelta(hours=1)
        late = self.ctl.meter(self.at)
        self.assertEqual((late["whole"], late["volumes"][0]["size_bytes"]), (False, None))
        one.unread = None
        # The time for the sizes ran out.
        self.assertIsNone(self.ctl.volumes_seen(0)[0]["size_bytes"])

    def test_a_volume_over_its_bytes_ends_its_box(self):
        made = self.ctl.create(self.asked(growth=4096 + 1000))
        command = self.far.sandboxes[made["id"]].command
        self.assertEqual(command[:2] + command[3:], ("bash", "-c", "oneiron", "/scratch", "5096"))
        plain = self.ctl.create(self.asked("l2", None))
        self.assertEqual(self.far.sandboxes[plain["id"]].command, ("sleep", "infinity"))
        with tempfile.TemporaryDirectory() as folder:
            empty = int(subprocess.run(["du", "-sb", folder], capture_output=True, text=True).stdout.split()[0])
            watch = subprocess.Popen(["bash", "-c", self.ctl.WATCH, "oneiron", folder, str(empty + 1000)])
            try:
                (Path(folder) / "file").write_bytes(b"x" * 1000)
                with self.assertRaises(subprocess.TimeoutExpired):
                    watch.wait(1.5)
                (Path(folder) / "file").write_bytes(b"x" * 1001)
                self.assertEqual(watch.wait(10), 3)
            finally:
                watch.kill()
                watch.wait()
        gone = subprocess.run(["bash", "-c", self.ctl.WATCH, "oneiron", folder, "1000"], timeout=10)
        self.assertEqual(gone.returncode, 3)

    def test_growth_without_a_bound_is_no_create(self):
        for growth in (0, -1, None, True, 1.5, "1", T):
            self.refused(400, "bad_request", self.ctl.create, self.asked(growth=growth))
        for field, value in (("owner_cap_bytes", None), ("margin_bytes", -1), ("pending_bytes", 5),
                             ("pending_bytes", {NAME: -1}), ("pending_bytes", None)):
            self.refused(400, "bad_request", self.ctl.create, self.asked(**{field: value}))
        self.assertEqual((self.far.calls, dict(self.ctl.kept)), ([], {}))


class Volumes(Case):
    def test_only_a_volume_this_app_made_is_its_own(self):
        theirs = self.far.volume(NAME, 7)
        self.refused(409, "volume_exists", self.ctl.create, self.asked())
        seen = self.ctl.volumes_seen(float("inf"))[0]
        self.assertEqual((seen["scratch"], seen["tags"], seen["mounted"]), (False, {}, None))
        self.refused(403, "not_scratch", self.ctl.delete_volume, NAME, theirs.object_id)
        # It appeared after the listing: the create itself does not take it over.
        self.far.volumes.clear()
        listed, self.ctl.volumes_seen = self.ctl.volumes_seen, lambda *_a, **_k: []
        self.far.volume(NAME, 7)
        self.refused(409, "volume_exists", self.ctl.create, self.asked("l2"))
        self.ctl.volumes_seen = listed
        self.assertEqual((self.count("create sandbox"), self.held()), (0, {}))
        self.assertFalse(any(key.startswith("v:") for key in self.ctl.kept))

    def test_a_delete_names_the_one_volume_and_needs_the_end_of_its_box(self):
        made = self.ctl.create(self.asked())
        one = made["volumes"][NAME]
        self.assertEqual(self.ctl.described("l1")["volumes"], {NAME: one})
        self.refused(409, "mounted", self.ctl.delete_volume, NAME, one)
        self.refused(409, "incarnation_mismatch", self.ctl.delete_volume, NAME, "vo-999")
        self.refused(400, "bad_request", self.ctl.delete_volume, NAME, "")
        row = self.ctl.kept.pop("s:l1")
        sandbox = self.far.sandboxes.pop(made["id"])
        # Nobody knows of the box any more: this is no proof that it ended.
        self.refused(409, "mounted", self.ctl.delete_volume, NAME, one)
        self.ctl.kept["s:l1"], self.far.sandboxes[made["id"]] = row, sandbox
        self.ctl.delete_sandbox("l1")
        # Another of the same name took its place: neither is touched.
        kept = self.far.volumes.pop(one)
        other = self.far.volume(NAME, 7)
        self.refused(409, "incarnation_mismatch", self.ctl.delete_volume, NAME, one)
        self.refused(403, "not_scratch", self.ctl.delete_volume, NAME, other.object_id)
        self.assertEqual(self.count("delete volume"), 0)
        self.far.volumes = {one: kept}
        self.assertEqual(self.ctl.delete_volume(NAME, one), {"state": "deleted"})
        self.assertEqual((self.far.volumes, self.count("delete volume")), ({}, 1))
        self.refused(403, "not_scratch", self.ctl.delete_volume, NAME, one)


class Creates(Case):
    def test_another_version_of_the_app_does_nothing_and_writes_nothing(self):
        for digest in (None, "", "blake3:theirs"):
            self.refused(409, "version_mismatch", self.ctl.create, self.asked(expected_ctl_digest=digest))
        self.assertEqual((self.far.calls, dict(self.ctl.kept)), ([], {}))

    def test_one_key_makes_one_sandbox(self):
        made = self.ctl.create(self.asked())
        again = self.ctl.create(self.asked())
        self.assertEqual((again["id"], again["created"], self.count("create sandbox")), (made["id"], False, 1))
        self.refused(409, "key_conflict", self.ctl.create, self.asked(cpu=4))
        self.refused(409, "too_late", self.ctl.create, self.asked("l2", None, accept_by="2027-01-02T11:59:59.000Z"))

    def test_no_charge_is_called_final(self):
        self.ctl.create(self.asked())
        page = self.ctl.meter(self.at)
        self.assertEqual([one["final"] for one in page["by_lease"]], [False])
        self.assertIsNone(page["billing"]["through"])
        self.assertEqual(page["billing"]["report_end"], "2027-01-02T11:00:00.000Z")


class Commands(Case):
    def start(self):
        self.ctl.create(self.asked(name=None))
        self.ctl.start_exec("l1", {"exec": "c1", "command": ["true"], "cwd": "", "timeout_s": 5})
        return next(iter(self.far.processes.values()))

    def read(self, start=0, length=100):
        seen = self.ctl.read_exec("l1", "c1", start, length)
        return seen["state"], seen["exit_code"], bytes.fromhex(seen["out"]), seen["out_len"]

    def test_a_read_starts_nothing_in_the_sandbox(self):
        process = self.start()
        for _ in range(3):
            self.assertEqual(self.read(), ("running", None, b"", 0))
        process.code, process.chunks = 7, [b"one ", b"\xfftwo"]
        self.assertEqual(self.read(0, 5), ("ended", 7, b"one \xff", 8))
        # From here on what was written down is served, and Modal is asked for nothing.
        self.far.processes.clear()
        self.assertEqual(self.read(5), ("ended", 7, b"two", 8))
        self.assertEqual(self.ctl.read_exec("l1", "c1", 0, 1)["took_ms"], 412)
        self.assertEqual(self.count("exec"), 1)
        self.refused(404, "not_found", self.ctl.read_exec, "l1", "c2", 0, 1)

    def test_a_command_that_modal_lost_is_neither_running_nor_ended(self):
        self.start()
        self.far.processes.clear()
        self.assertEqual(self.read(), ("unknown", None, b"", 0))
        self.ctl.kept["x:l1:c1"] = {"digest": "of a start that was not confirmed"}
        self.assertEqual(self.read()[0], "unknown")

    def test_an_output_is_kept_up_to_a_bound(self):
        process = self.start()
        process.code, process.chunks = 0, [b"x" * self.ctl.OUT_KEPT, b"y" * 9]
        seen = self.ctl.read_exec("l1", "c1", 0, 1 << 30)
        self.assertEqual((len(seen["out"]) // 2, seen["out_len"]), (self.ctl.OUT_MAX, self.ctl.OUT_KEPT))
        self.assertTrue(seen["cut"] and seen["truncated"])

    def test_a_command_writes_to_one_stream_and_its_times_to_the_other(self):
        run = lambda *command: subprocess.run(
            ["bash", "-c", self.ctl.RUN, "oneiron", "/", "1", *command], capture_output=True, timeout=20)
        done = run("bash", "-c", "pwd; echo err >&2; exit 7")
        self.assertEqual((done.returncode, done.stdout), (7, b"/\nerr\n"))
        times = [int(one) for one in done.stderr.split()]
        self.assertTrue(len(times) == 2 and times[0] <= times[1])
        self.assertEqual(run("sleep", "9").returncode, 124)


if __name__ == "__main__":
    unittest.main()

#!/usr/bin/env python3
"""Judge the one commit a landing would push (row lane-land-only-on-matching-proof).

`program.land` starts this file for a place that declares what it requires (the Setting `program.land.required`): from
its installed path, which nobody writes and no worktree holds, as `python3 -I -B`, in `/`, with none of the builder's
environment. It only reads. The repository gives it objects and nothing else: no configuration, hook, replacement or
graft of it is used, and what is made again here goes to a folder of its own that ends with the call.

  day_check.py subjects <git folder> <base>            before a landing: what each outside check is asked about
  day_check.py judge    <git folder> <base> <commit>   in the landing's turn, before its checks and before its push

Standard input holds the landing's question, as `program.land` writes it (`Asked` in packs/pack-program/src/ahead.rs).
Both make the squash, the stamp and the commit again on <base>, and bind a verdict to all of these, in this order:

  target         the remote and the branch
  tree, commit   the final tree and the final commit
  range          <base>..<commit>, and that it holds that commit alone
  parent, stack  where the hand-in left the target, and its own commits from there, the oldest first
  inputs:<step>  for each declared step what its answer rests on: the host's files it names, by content,
                 the caller's private list, the gitleaks executable, wall commands and receipt execution settings

`subjects` prints a JSON object: the candidate (one digest of it all), the commit, the policy that the Owner names a
referee for in `program.review.policy`, and for each outside check the subject of its `program.review` request.

`judge` prints `candidate <digest>`, then for each step it answers for `green <step> <digest>` or
`held <step>: <cause>`. Of all current Ahead requests for the work at the place, an outside check needs one about
EXACTLY this subject that stands cleared, as the place's own reader reads it in the vault now, by an empowered referee
who neither asked for it nor built the hand-in; and none about it may stand rejected. Exit 0: it ran to its end. Any
other exit answers for nothing.
"""
from fnmatch import fnmatchcase
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

# Answered in the landing's turn, by its walls or here. Any other name is an outside check.
IN_TURN = ("scan", "guard", "gitleaks", "names", "filenames", "stamp")
# A landing sent again at its host's start may be there before the door is.
DOOR_SECONDS = 15
LANDING = {"NAME": "oneiron-landing", "EMAIL": "landing@oneiron.invalid"}


class Held(Exception):
    """The steps that do not stand, each as `<step>: <cause>`."""


def plain(text):
    """A path or an answer as a part of one line of the record."""
    return "".join(c if c.isprintable() and c not in "|;" else "?" for c in str(text))[:300]


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def ident(kind, value):
    """An Id of the vault's form (the rule byte 01, then 32 bytes) for a value of that kind."""
    return "01" + digest([kind, value])


def contents(path):
    """A host file by its bytes; a folder by every file under it."""
    path = Path(path)
    if not path.is_dir():
        return hashlib.sha256(path.read_bytes()).hexdigest()
    under = sorted(path.rglob("*"))
    if any(part.is_symlink() and part.is_dir() for part in under):
        raise OSError("it links to a folder")
    return [[str(part.relative_to(path)), contents(part)] for part in under if not part.is_dir()]


def rules(path):
    """The lines of a list that say something."""
    lines = [line.strip() for line in Path(path).read_text(encoding="utf-8").splitlines()]
    return [line for line in lines if line and not line.startswith("#")]


class Objects:
    """The repository's objects under a Git folder of our own, which takes what is made here."""

    def __init__(self, folder, git_folder):
        self.folder = folder
        self.env = {"PATH": os.environ.get("PATH", os.defpath), "LC_ALL": "C", "HOME": folder,
                    "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull, "GIT_NO_REPLACE_OBJECTS": "1",
                    "GIT_INDEX_FILE": f"{folder}/index"}
        self.git("init", "-q", "--bare", "--template=", "own")
        self.env["GIT_DIR"] = f"{folder}/own"
        theirs = Path(git_folder, "objects").resolve(strict=True)
        Path(folder, "own/objects/info/alternates").write_bytes(os.fsencode(f"{theirs}\n"))

    def git(self, *args, data=None, env=None):
        told = subprocess.run(["git", *args], cwd=self.folder, env=self.env | (env or {}), input=data,
                              capture_output=True)
        if told.returncode:
            why = (told.stderr or told.stdout).decode(errors="replace").strip().splitlines()
            raise ValueError(f"git {args[0]} exited {told.returncode}: {plain(why[-1] if why else 'no word')}")
        return told.stdout

    def lines(self, *args):
        return self.git(*args).decode().split()

    def commit(self, asked, base, stamp):
        """The squash of the hand-in onto the base, stamped: its tree and its commit, the same made anywhere."""
        head = asked["head"]
        try:
            # with the base's own attributes, as a merge in a checkout of it reads them
            tree, = self.lines("-c", f"attr.tree={base}", "merge-tree", "--write-tree", "--no-messages", base, head)
        except ValueError as error:
            raise Held(f"squash: rejecting: the hand-in does not merge onto {base[:12]} ({error})")
        if stamp:
            self.git("read-tree", tree)
            try:
                self.git("apply", "--cached", "--whitespace=nowarn", "-", data=stamp)
            except ValueError as error:
                raise Held(f"stamp: rejecting: it does not apply to the squash on {base[:12]} ({error})")
            tree, = self.lines("write-tree")
        when = max(int(self.git("show", "-s", "--format=%ct", commit)) for commit in (base, head))
        env = {f"GIT_{role}_{part}": value for role in ("AUTHOR", "COMMITTER")
               for part, value in (LANDING | {"DATE": f"@{when} +0000"}).items()}
        message = f"{asked['work']}: landed\n\nFrom the branch {asked['branch']} at {head}.\n"
        commit = self.git("commit-tree", tree, "-p", base, data=message.encode(), env=env)
        return tree, commit.decode().strip()

    def named(self, base, commit):
        """Every path the range adds or changes; one it takes away is no path it brings."""
        raw = self.git("diff-tree", "-r", "-z", "--name-only", "--no-renames", "--diff-filter=d", base, commit)
        return [path.decode(errors="surrogateescape") for path in raw.split(b"\0") if path]


class Day:
    """One landing on one base, with everything its verdicts are about made again."""

    def __init__(self, asked, objects, base):
        head = asked["head"]
        if not all(re.fullmatch("[0-9a-f]{40}", commit) for commit in (base, head)):
            raise ValueError("a base and a hand-in are whole commit ids")
        self.asked, self.objects, self.base = asked, objects, base
        self.steps = {}
        for step in asked["rule"]["steps"]:
            step.setdefault("inputs", [])
            step.setdefault("members", [])
            self.steps[step["name"]] = step
        self.policy = ident("policy", asked["rule"])
        self.stamp = [f"{folder}/{head}.diff" for folder in self.paths("stamp")]
        inputs = self.inputs()
        tree, self.commit = objects.commit(asked, base, b"".join(Path(path).read_bytes() for path in self.stamp))
        self.bound = {
            "target": [asked["remote"], asked["target"]],
            "tree": tree,
            "commit": self.commit,
            "range": objects.lines("rev-list", f"{base}..{self.commit}"),
            "parent": objects.lines("merge-base", "--all", base, head),
            "stack": objects.lines("rev-list", "--reverse", f"{base}..{head}"),
        } | {f"inputs:{name}": value for name, value in inputs.items()}
        self.manifest = [ident(name, value) for name, value in self.bound.items()]
        self.candidate = digest(self.subject("candidate"))

    def paths(self, name):
        return self.steps[name]["inputs"] if name in self.steps else []

    def inputs(self):
        """What each step's answer rests on. A file it needs and has not is said by the step's name, before anything
        that would differ with it."""
        found, faults = {}, []
        for name in self.steps:
            files = []
            paths = self.stamp if name == "stamp" else self.paths(name)
            if name in ("names", "filenames", "stamp") and not paths:
                faults.append(f"{name}: not configured: the place names no file for it")
            for path in paths:
                try:
                    files.append(contents(path))
                    if name in ("names", "filenames") and not rules(path):
                        raise OSError("it holds no line")
                except (OSError, ValueError) as error:
                    why = getattr(error, "strerror", None) or error
                    faults.append(f"{name}: not configured: {plain(path)} does not read ({plain(why)})")
            command = self.asked["settings"].get(name)
            if name in ("done", "build"):
                command = {key: self.asked[key] for key in ("done", "env", "fence", "admitted", "build")}
            if name == "gitleaks":
                tool = shutil.which("gitleaks")
                if not tool:
                    faults.append("gitleaks: not installed: the PATH of this machine has none")
                else:
                    try:
                        resolved = Path(tool).resolve(strict=True)
                        command = [tool, str(resolved), contents(resolved)]
                    except OSError as error:
                        faults.append(f"gitleaks: not installed: {plain(error)}")
            found[name] = [command, files]
        private = self.asked["private"]
        if private:
            try:
                # The shell reads relative paths in the repository; the installed judge starts in /.
                path = Path(os.environ.get("LAND_REPO", "."), private).absolute()
                found["names/private"] = [private, str(path), hashlib.sha256(path.read_bytes()).hexdigest()]
            except OSError as error:
                faults.append(f"names: not configured: the supplied private list does not read ({plain(error)})")
        if faults:
            raise Held(*faults)
        return found

    def subject(self, check):
        asked = self.asked
        return {"work": asked["work"], "phase": "Ahead", "place": asked["place"], "task": asked["task"],
                "attempt": asked["attempt"], "base": self.base, "hand_in": asked["head"],
                "manifest": self.manifest, "checker": ident("checker", check), "policy": self.policy}

    def outside(self):
        """Every outside check by name, and each member of one as a check of its own."""
        return [check for name, step in self.steps.items() if name not in IN_TURN
                for check in [name, *(f"{name}/{member}" for member in step["members"])]]

    def forbidden(self):
        """The filename wall: the paths the range brings under a forbidden name, whatever their text."""
        names = [rule for path in self.paths("filenames") for rule in rules(path)]
        return [path for path in self.objects.named(self.base, self.commit)
                if any(fnmatchcase(part, name) for name in names for part in [path, *path.split("/")])]

    def drift(self, was):
        """In what a subject that was judged is another than this one."""
        now = self.subject("candidate")
        gaps = [part for part in ("work", "place", "task", "attempt", "base", "hand_in", "policy")
                if was[part] != now[part]]
        if len(was["manifest"]) != len(self.manifest):
            return [*gaps, "manifest"]
        return gaps + [name for name, old, new in zip(self.bound, was["manifest"], self.manifest) if old != new]

    def unanswered(self, check, reviews):
        """Why the outside answer to a check does not stand for this candidate; none: it is green."""
        want = self.subject(check)
        if not (want["task"] and want["attempt"]):
            return "missing: the hand-in names no task and no try, so no outside verdict is about it"
        asked = [seen for seen in reviews if seen["subject"]["checker"] == want["checker"]]
        if not asked:
            return "missing: no outside review of it is asked for this work"
        about = [seen for seen in asked if seen["subject"] == want]
        if not about:
            nearest = min((self.drift(seen["subject"]) for seen in asked), key=len)
            return f"drifted: what was judged outside had another {', '.join(nearest)}"
        states = {seen["status"] for seen in about}
        if "Dissent" in states:
            return "rejecting: the outside verdict on this candidate rejects it"
        for seen in about:
            own = {seen["issuer"], *self.asked["builders"]}
            last = seen["history"][-1] if seen["history"] else None
            if seen["status"] == "Cleared" and last["id"] == seen["effective"] and last["reviewer"] not in own:
                return None
        if "Cleared" in states:
            return "unanswered: only a builder of the hand-in cleared it, which is no outside verdict"
        if "Stale" in states:
            return "drifted: its referee is no longer named in program.review.policy"
        return "unanswered: it is asked outside and no verdict is filed"


class Door:
    """The vault as the place's own reader sees it now."""

    def __init__(self, asked):
        client = asked["rule"]["client"]
        self.start = [os.environ.get("ONEIRON_PROGRAM") or "oneiron", "--as", client["reader"], "call"]
        self.env = {"PATH": os.environ.get("PATH", os.defpath), "ONEIRON_DOOR": client["door"]}
        self.place = json.dumps(asked["place"])
        self.until = time.monotonic() + DOOR_SECONDS

    def call(self, verb, args):
        while True:
            told = subprocess.run([*self.start, verb, "--place", self.place, json.dumps(args)], cwd="/",
                                  env=self.env, capture_output=True, timeout=60)
            try:
                reply = json.loads(told.stdout)
                break
            except ValueError:
                if time.monotonic() > self.until:
                    raise ValueError(f"{verb}: no answer through the door {self.env['ONEIRON_DOOR']}")
                time.sleep(0.2)
        if told.returncode or reply.get("answer") != "done":
            raise ValueError(f"{verb} was not answered: {plain(json.dumps(reply))}")
        return reply["output"]


def moved(asked, door):
    """What the landing no longer finds as it was asked: the Settings of its steps, the hand-in it carries."""
    faults = []
    for step, (key, text) in asked["settings"].items():
        if door.call("setting.read", key)["value"].get("Text", "").strip() != text:
            faults.append(f"{step}: drifted: the Setting {key} changed since this landing was asked")
    kept = door.call("program.landing", asked["work"])
    if [kept["state"], kept["head"].strip().lower(), kept["branch"], kept["attempt"]] \
            != ["Landing", asked["head"], asked["branch"], asked["kept"]]:
        faults.append("hand-in: drifted: the work holds another hand-in than the one this landing carries")
    return faults, kept


def judge(day, tip):
    """The steps that are green here and the ones that are not, each with its cause."""
    if day.commit != tip or day.objects.lines("rev-list", f"{day.base}..{tip}") != [tip]:
        return [], [f"squash: drifted: made again it is {day.commit}, and the landing holds {plain(tip)}"]
    door = Door(day.asked)
    faults, kept = moved(day.asked, door)
    if faults:
        return [], faults
    green = [name for name in ("stamp", "filenames") if name in day.steps]
    hits = day.forbidden()
    if hits:
        green.remove("filenames")
        faults.append(f"filenames: rejecting: a forbidden name in the range: {', '.join(map(plain, hits[:5]))}")
    outside = day.outside()
    requests = kept["delta"]["requests"] if outside else []
    reviews = [door.call("program.review_read", {"request": request}) for request in requests]
    for check in outside:
        why = day.unanswered(check, reviews)
        if why:
            faults.append(f"{check}: {why}")
        else:
            green.append(check)
    return green, faults


def main(mode, git_folder, base, tip=None):
    asked = json.load(sys.stdin.buffer)
    with tempfile.TemporaryDirectory(prefix="oneiron-day-check.") as folder:
        try:
            day = Day(asked, Objects(folder, git_folder), base)
        except Held as held:
            print("\n".join(f"held {fault}" for fault in held.args))
            return 0 if mode == "judge" else 1
        if mode == "subjects":
            print(json.dumps({"candidate": day.candidate, "commit": day.commit, "policy": day.policy,
                              "subjects": {check: day.subject(check) for check in day.outside()}}))
            return 0
        green, faults = judge(day, tip)
    print("candidate", day.candidate)
    for step in green:
        print("green", step, day.candidate)
    for fault in faults:
        print("held", fault)
    return 0


if __name__ == "__main__":
    if [len(sys.argv), *sys.argv[1:2]] not in ([4, "subjects"], [5, "judge"]):
        sys.exit(__doc__)
    sys.exit(main(*sys.argv[1:]))

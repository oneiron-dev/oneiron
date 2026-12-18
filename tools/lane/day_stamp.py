"""Prepare a lane merge, without checking out or staging anything in the caller.

Import this file from the lane installation, not from a hand-in (python3 -I -B).
Only Git objects escape the temporary checkout. In particular, neither Cargo's
probe nor its lockfile update is part of the index used for the answer.
"""

from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


_VERSION = re.compile(r"^pub const VERSION: Version = Version::new\((\d+), (\d+), (\d+)\);$", re.M)
_PIN = r"\d+\.\d+\.\d+ [0-9a-f]{64}"
_HOLDS = re.compile(
    r'declaration_pin::holds\(\s*&(\[crate::declaration\(\)\]|crate::declarations\(\)),'
    rf'\s*"({_PIN})",?\s*\);'
)
# The two forms of a caller pin: a named constant or the literal in the line check.
_COPY = re.compile(
    r'^(?:const PIN(?:_LINE)?: &str = '
    r'|[ \t]*let line = format!\([^;]*declaration\.content_hash\(\)[^;]*;\s*'
    r'assert_eq!\(\s*line,\s*)'
    rf'"({_PIN})"', re.M
)


def _require(condition, reason):
    if not condition:
        raise ValueError(reason)


class _Scratch:
    def __init__(self, folder):
        self.root = folder / "tree"
        self.root.mkdir()
        git_dir = subprocess.check_output(["git", "rev-parse", "--absolute-git-dir"], text=True)
        self.env = dict(os.environ, GIT_DIR=git_dir.strip(), GIT_WORK_TREE=str(self.root),
                        GIT_INDEX_FILE=str(folder / "index"))

    def git(self, *args, data=None):
        return subprocess.check_output(["git", *args], cwd=self.root, env=self.env,
                                       input=data, stderr=subprocess.PIPE).decode()

    def patch(self, before, after):
        return self.git("diff", "--no-color", "--no-ext-diff", "--no-textconv", "--full-index",
                        "--binary", "--no-renames", "--src-prefix=a/", "--dst-prefix=b/",
                        before, after)

    def indexed(self, path):
        # Generate from the unstamped Git blob, never from build output.
        return self.git("show", ":" + str(path.relative_to(self.root)))

    def stage(self, path, text):
        path.write_text(text)
        self.git("--literal-pathspecs", "add", "--", path)

    def checkout(self, tree):
        self.git("read-tree", "--reset", "-u", tree)

    def contribution(self, commit):
        # Check protected inputs against the hand-in's *own* parent, even if an
        # edit would disappear when merged with the newer base.
        tip, parent = self.git("rev-list", "-1", "--parents", commit).split()
        _require(tip == commit, "not a commit")
        paths = self.git("diff-tree", "--no-renames", "-r", "-z", "--name-only", parent, tip)
        packs = set()
        for path in paths.split("\0")[:-1]:
            match = re.fullmatch(r"packs/(pack-[a-z0-9-]+)/(.+)", path)
            _require(match, f"outside pack inputs: {path}")
            pack, part = match.groups()
            _require(not part.startswith(("tests/", ".")) and
                     part not in ("src/tests.rs", "build.rs", "Cargo.toml", "Cargo.lock"),
                     f"protected path: {path}")
            packs.add(pack)
        patch = self.patch(parent, tip)
        protected = r"\bconst\s+VERSION\s*:\s*Version\b|declaration_pin::|^[-+]mod tests;$|" + _PIN
        for line in patch.splitlines():
            if line.startswith(("+", "-")):
                _require(not re.search(protected, line), "hand-edited version or pin")
            _require(not line.startswith(("new mode", "old mode", "new file mode 12",
                                          "new file mode 16")), "not a regular pack edit")
        return patch, packs


class _Pack:
    """Locate generated slots in the actual base, before applying any hand-in."""

    def __init__(self, scratch, name):
        self.name = name
        src = scratch.root / "packs" / name / "src"
        self.tests = src / "tests.rs"
        [(self.expression, self.pin)] = _HOLDS.findall(self.tests.read_text())
        [(self.source, version)] = [(path, v) for path in src.rglob("*.rs")
                                    for v in _VERSION.findall(path.read_text())]
        self.version = tuple(map(int, version))
        _require(self.pin.split()[0] == ".".join(version), f"inconsistent VERSION: {name}")

    def bump(self, scratch, delta):
        major, minor, patch = self.version
        if delta == "adds":
            patch += 1
        else:
            minor, patch = minor + 1, 0
        text = scratch.indexed(self.source)
        version = f"{major}, {minor}, {patch}"
        new, count = _VERSION.subn(f"pub const VERSION: Version = Version::new({version});", text)
        _require(count == 1, f"missing VERSION: {self.name}")
        scratch.stage(self.source, new)
        return f"{major}.{minor}.{patch}"

    def repin(self, scratch, line, callers):
        text = scratch.indexed(self.tests)
        [own] = _HOLDS.finditer(text)
        # Look up *old* pins in the index. A comment, an unrelated
        # assertion or another string containing the digest is never a slot.
        paths = scratch.git("grep", "--cached", "-lzF", self.pin, "--", "*.rs")
        scratch.stage(self.tests, _replace(text, own.span(2), line))
        for path in paths.split("\0")[:-1]:
            if "/tests/" not in path:
                continue
            file = scratch.root / path
            text = scratch.indexed(file)
            matches = [m for m in _COPY.finditer(text) if m[1] == self.pin]
            if matches:
                [slot] = matches
                _require(path not in callers, f"ambiguous pin: {path}")
                scratch.stage(file, _replace(text, slot.span(1), line))
                callers[path] = line


def _replace(text, span, value):
    start, end = span
    return text[:start] + value + text[end:]


# Ask Rust for both the real line (including the ordered hash of hashes) and
# canonical values to compare. Only the two expressions accepted by _HOLDS
# can supply calls. The probe is an untracked member of the scratch workspace.
_PROBE = r'''
#[path = "../../../packs/declaration_pin.rs"]
mod declaration_pin;
use core_pack_api::Declaration;

fn emit(name: &str, declarations: &[Declaration], base_pin: &str) {
    if std::env::args().nth(1).as_deref() == Some("base") {
        declaration_pin::holds(declarations, base_pin);
    }
    let line = declaration_pin::line(declarations);
    let values: Vec<_> = declarations.iter().map(Declaration::canonical).collect();
    println!("{}", serde_json::to_string(&(name, line, values)).unwrap());
}

fn main() {
'''


def _install_probe(root, packs):
    folder = root / "proofs/lane-stamp-probe"
    (folder / "src").mkdir(parents=True)
    manifest = '''[package]
name = "lane-stamp-probe"
version.workspace = true
edition.workspace = true
publish = false
[dependencies]
core-pack-api.workspace = true
serde_json.workspace = true
'''
    source = _PROBE
    for name, pack in packs.items():
        manifest += f'{name} = {{ path = "../../packs/{name}" }}\n'
        expr = pack.expression.replace("crate::", name.replace("-", "_") + "::")
        source += f'    emit("{name}", &{expr}, "{pack.pin}");\n'
    (folder / "Cargo.toml").write_text(manifest)
    (folder / "src/main.rs").write_text(source + "}\n")


def _measure(root, packs, stage):
    if not packs:
        return {}
    output = subprocess.check_output(
        ["cargo", "run", "--quiet", "--offline", "--config", "profile.dev.opt-level=0",
         "-p", "lane-stamp-probe", "--", stage], cwd=root, text=True)
    rows = [json.loads(line) for line in output.splitlines()]
    result = {name: (pin, values) for name, pin, values in rows}
    _require(result.keys() == packs.keys() and len(rows) == len(packs), "incomplete declarations")
    return result


def _items(values):
    return Counter(json.dumps(item, sort_keys=True) for item in values)


def _extends(old, new):
    # A collection may gain entries. An existing entry (e.g. a verb with
    # its input, output and access) must survive as a whole, not just by name.
    if isinstance(old, list):
        return _items(old) <= _items(new)
    if isinstance(old, dict):
        return all(k in new and _extends(v, new[k]) for k, v in old.items())
    return old == new


def _delta(before, after):
    old_line, old = before
    line, new = after
    _require(old_line.split()[0] == line.split()[0], "hand-edited declaration version")
    if old_line == line:
        return "none"
    # Wire order is part of the pin. New wires may appear between old ones.
    remaining = iter(new)
    for declaration in old:
        match = next((d for d in remaining if d["name"] == declaration["name"]), None)
        if match is None or not _extends(declaration, match):
            return "changes"
    return "adds"


def _stamp(scratch, packs, original, merged):
    versions = {}
    for name, pack in packs.items():
        delta = _delta(original[name], merged[name])
        if delta != "none":
            versions[name] = pack.bump(scratch, delta)
    if not versions:
        return {}

    # Rebuild with the new VERSION rather than assuming it only appears in
    # the version field. Refuse a stamp that itself changes the public shape.
    stamped = _measure(scratch.root, packs, "stamp")
    callers = {}
    for name, (pin, declarations) in stamped.items():
        old_pin, old = merged[name]
        _require(pin.split()[0] == versions.get(name, old_pin.split()[0]), "VERSION did not take")
        for d, previous in zip(declarations, old, strict=True):
            _require(dict(d, version=previous["version"]) == previous, "version-dependent shape")
        if name in versions:
            packs[name].repin(scratch, pin, callers)
    return callers


def _merge(scratch, base, handins, intents):
    _require(isinstance(intents, list) and len(handins) == len(intents),
             "one intent map per hand-in")
    for oid in [base, *handins]:
        _require(re.fullmatch("[0-9a-f]{40}", oid), "expected full commit id")
    _require(scratch.git("cat-file", "-t", base).strip() == "commit", "not a base commit")
    tree = scratch.git("rev-parse", base + "^{tree}").strip()
    scratch.checkout(tree)
    steps = []
    touched = set()
    for tip, intent in zip(handins, intents):
        _require(isinstance(intent, dict), "expected intent map")
        for name, claim in intent.items():
            _require(re.fullmatch("pack-[a-z0-9-]+", name) and
                     (scratch.root / "packs" / name / "Cargo.toml").is_file(), "unknown pack")
            _require(claim in ("none", "adds", "changes"), "invalid intent")
        patch, names = scratch.contribution(tip)
        touched.update(names)
        # Use the parent blobs in the full-index patch for a three-way merge.
        # No branch, HEAD or cherry-pick state is needed in the caller.
        if patch:
            scratch.git("apply", "--index", "--3way", data=patch.encode())
            tree = scratch.git("write-tree").strip()
        steps.append((tree, intent))
    scratch.checkout(base)
    return tree, steps, touched


def _prepare(scratch, base, handins, intents):
    tree, steps, touched = _merge(scratch, base, handins, intents)
    packs = {name: _Pack(scratch, name) for name in sorted(touched)}
    if packs:
        _install_probe(scratch.root, packs)
    original = current = _measure(scratch.root, packs, "base")
    # Judge every prefix. A later hand-in cannot authorize or hide a delta
    # introduced by an earlier one. But bump only once, from base to final.
    for prefix, intent in steps:
        scratch.checkout(prefix)
        previous, current = current, _measure(scratch.root, packs, "merge")
        for name in packs.keys() | intent.keys():
            delta = _delta(previous[name], current[name]) if name in packs else "none"
            _require(intent.get(name, "none") == delta, f"inconsistent intent: {name} ({delta})")

    callers = _stamp(scratch, packs, original, current)
    stamped = scratch.git("write-tree").strip()
    diff = scratch.patch(tree, stamped)
    inputs = json.dumps([base, handins, intents, stamped], sort_keys=True).encode()
    return {"tree": stamped, "generated_diff": diff, "caller_pins": callers,
            "check_input_digest": hashlib.sha256(inputs).hexdigest()}


def prepare(base, ordered_handins, intents):
    """Return a replayable stamp and tree, or a conflict without a tree."""
    try:
        with tempfile.TemporaryDirectory() as folder:
            return _prepare(_Scratch(Path(folder)), base, ordered_handins, intents)
    except (ValueError, TypeError, OSError, subprocess.CalledProcessError) as error:
        return {"conflict": True, "reason": str(error)}

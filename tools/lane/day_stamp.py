"""Prepare a lane merge, without checking out or staging anything in the caller.

Import this file from the lane installation, not from a hand-in (python3 -I -B).
Only Git objects escape the temporary checkout. In particular, neither Cargo's
probe nor its lockfile update is part of the index used for the answer.
"""

from collections import Counter
import contextlib
import fcntl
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
# Git and Cargo controls are protected even below the root, but e.g. a tool's
# own .gitignore does not control how the landing reads or builds the tree.
_LANDING = re.compile(r"^\.git|(?:^|/)(?:VERSION$|(?:\.git(?:attributes|modules)?|\.cargo)(?:/|$))"
                      r"|^packs/declaration_pin\.rs$")
_CARGO_TEST = re.compile(r"^[ \t]*(?:auto)?tests?[ \t]*=.*$", re.M)
# Scan Rust items with comments removed and literals masked. Keep their original
# literals for the comparisons (in particular the pins and #[path] attributes).
_TOKEN = re.compile(
    r'//[^\n]*|/\*|r(?P<hashes>#{0,255})".*?"(?P=hashes)|"(?:[^"\\]|\\.)*"'
    r"|'(?:[^'\\\n]|\\(?:x[\da-fA-F]{2}|u\{[\da-fA-F_]+\}|.))'", re.S)
_COMMENT = re.compile(r"/\*|\*/")
_BODY = re.compile(r"[;{}]")
_BRACE = re.compile(r"[{}]")
_ATTRS = r"^[ \t]*(?:#\[[^\]]*\]\s*)*"
_GUARD = re.compile(_ATTRS + r"mod\s+(?:tests|declaration_pin)\s*;", re.M)
_INNER_CFG = re.compile(r"^[ \t]*#!\[\s*cfg(?:_attr)?\b[^\]]*\]", re.M)
_FN = re.compile(_ATTRS + r"(?:pub(?:\([a-z]+\))? )?fn\s+(\w+)", re.M)
_PIN_CONST = re.compile(rf'\bconst\s+(\w+)\s*:\s*&str\s*=\s*"{_PIN}"')
_INCLUDE = re.compile(r"\binclude(?:_str|_bytes)?\s*!\s*[(\[{]\s*")
_INCLUDE_PATH = re.compile(r'"([^"\\]*)"|r(#{0,255})"(.*?)"\2', re.S)
_OWN = re.compile(r"packs/(pack-[a-z0-9-]+)/.+")
# The workspace's own build files: a change to one can change every pack.
_BUILD = {"Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml"}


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

    def blob(self, oid):
        # The text of a blob, or "" for the zero id of a side without the file.
        return self.git("cat-file", "blob", oid) if oid.strip("0") else ""

    def contribution(self, commit):
        # Check protected inputs against the hand-in's *own* parent, even if an
        # edit would disappear when merged with the newer base.
        tip, parent = self.git("rev-list", "-1", "--parents", commit).split()
        _require(tip == commit, "not a commit")
        raw = self.git("diff-tree", "--no-renames", "-r", "-z", parent, tip).split("\0")[:-1]
        for entry, path in zip(raw[::2], raw[1::2]):
            _require(not _LANDING.search(path), f"protected path: {path}")
            old_mode, new_mode, before, after, _ = entry.removeprefix(":").split()
            _require({old_mode, new_mode} <= {"000000", "100644", "100755"},
                     f"not a regular file: {path}")
            _require(old_mode == new_mode or "000000" in (old_mode, new_mode),
                     f"mode change: {path}")
            if path.endswith((".rs", "Cargo.toml")):
                _keeps_pins(path, self.blob(before), self.blob(after))
        patch = self.patch(parent, tip)
        protected = r"\bconst\s+VERSION\s*:\s*Version\b|declaration_pin::|^[-+]mod tests;$|" + _PIN
        for line in patch.splitlines():
            if line.startswith(("+", "-")):
                _require(not re.search(protected, line), "hand-edited version or pin")
        return patch, raw[1::2]


def _keeps_pins(path, before, after):
    # A NUL byte would make Git hide the lines from the patch. What checks a pin
    # or its copy, and what keeps it checked, stays as the landing wrote it; the
    # rest of the file, around them, is the hand-in's.
    _require("\0" not in before + after, f"not a text edit: {path}")
    cargo = path.endswith("Cargo.toml")
    _require(_guarded(before, cargo) == _guarded(after, cargo), f"pin check: {path}")


def _balanced_end(text, start, tokens, opening):
    # Start just after an opening delimiter. Rust block comments nest too.
    depth = 1
    for token in tokens.finditer(text, start):
        depth += 1 if token[0] == opening else -1
        if not depth:
            return token.end()
    return len(text)


def _rust_views(text):
    """Return comment-free Rust and its literal-masked twin, at matching offsets."""
    source, code = [], []
    pos = 0
    while token := _TOKEN.search(text, pos):
        source.append(text[pos:token.start()])
        code.append(source[-1])
        pos = token.end()
        if token[0].startswith("/"):
            if token[0] == "/*":
                pos = _balanced_end(text, pos, _COMMENT, "/*")
            source.append(" ")
            code.append(" ")
        else:
            source.append(token[0])
            code.append("@" * len(token[0]))
    return "".join(source) + text[pos:], "".join(code) + text[pos:]


def _guarded(text, cargo=False):
    if cargo:
        return Counter(map(_code, _CARGO_TEST.findall(text)))
    text, code = _rust_views(text)
    pins = [m for m in _PIN_CONST.finditer(text) if code[m.start()] != "@"]
    items = [m[0] for m in pins]
    items.extend(text[m.start():m.end()] for m in _GUARD.finditer(code))
    items.extend(_pin_checks(text, code, [m[1] for m in pins]))
    if items:
        items.extend(text[m.start():m.end()] for m in _INNER_CFG.finditer(code))
    return Counter(map(_code, items))


def _code(item):
    # Blank lines may move with an edit beside an item; its attributes and code may not.
    return "\n".join(line.strip() for line in item.splitlines() if line.strip())


def _pin_checks(text, code, names):
    # Check the complete function, including its attributes, for both a pack's
    # pin and a caller's assertion against a literal or named copy.
    uses = re.compile("|".join([r"\bdeclaration_pin\s*::\s*holds\b",
                                *(rf"\b{name}\b" for name in names)]))
    for fn in _FN.finditer(code):
        brace = _BODY.search(code, fn.end())
        if not brace or brace[0] != "{":
            continue
        end = _balanced_end(code, brace.end(), _BRACE, "{")
        item = text[fn.start():end]
        if (fn[1] == "declaration_pin" or uses.search(code, fn.start(), end)
                or re.search(_PIN, item)):
            yield item


class _Pack:
    """Locate generated slots in the actual base, before applying any hand-in."""

    def __init__(self, scratch, name):
        self.name = name
        src = scratch.root / "packs" / name / "src"
        self.tests = src / "tests.rs"
        [(self.expression, self.pin)] = _HOLDS.findall(self.tests.read_text())
        # A crate can have several modules with the same version. Measurement
        # checks the pinned declaration; only a bump needs a unique write slot.
        self.slots = [(path, v) for path in src.rglob("*.rs")
                      for v in _VERSION.findall(path.read_text())]
        [version] = {v for _, v in self.slots}
        self.version = tuple(map(int, version))
        _require(self.pin.split()[0] == ".".join(version), f"inconsistent VERSION: {name}")

    def bump(self, scratch, delta):
        major, minor, patch = self.version
        if delta == "adds":
            patch += 1
        else:
            minor, patch = minor + 1, 0
        [(source, _)] = self.slots
        text = scratch.indexed(source)
        version = f"{major}, {minor}, {patch}"
        new, count = _VERSION.subn(f"pub const VERSION: Version = Version::new({version});", text)
        _require(count == 1, f"missing VERSION: {self.name}")
        scratch.stage(source, new)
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


def _reads_changed(folder, changed):
    # Cargo metadata does not list files read by Rust's include macros. Paths
    # are relative to the source, not the manifest. For computed paths let the
    # declaration probe decide rather than guessing what Rust will expand.
    for source in folder.rglob("*.rs"):
        text = source.read_text()
        if "include" not in text:
            continue
        text, code = _rust_views(text)
        for site in _INCLUDE.finditer(code):
            path = _INCLUDE_PATH.match(text, site.end())
            if not path or (source.parent / (path[1] or path[3])).resolve() in changed:
                return True
    return False


def _affected(root, paths):
    """A pack's own inputs move it; build or shared inputs can move all packs."""
    if not paths:
        return set()
    names = {match[1] for match in map(_OWN.fullmatch, paths) if match}
    shared = _shared(root)
    changed = {(root / path).resolve() for path in paths}
    packs = [toml.parent for toml in (root / "packs").glob("pack-*/Cargo.toml")]
    if paths & _BUILD or any(path.startswith(shared) for path in paths) or any(
            _reads_changed(root / folder, changed) for folder in shared):
        names.update(folder.name for folder in packs)
    else:
        names.update(folder.name for folder in packs if folder.name not in names
                     and _reads_changed(folder, changed))
    return {name for name in names if _declares(root / "packs" / name)}


def _declares(folder):
    # A pack with a pin or a VERSION is measured (and refused by _Pack when it
    # lacks the other). One with neither, such as a pack of plain forms, has no
    # declaration a change could move and nothing to stamp.
    texts = [path.read_text() for path in (folder / "src").rglob("*.rs")]
    return any(_VERSION.search(text) or "declaration_pin::holds" in text for text in texts)


def _shared(root):
    # Cargo's own graph: the folders of the workspace crates under the packs
    # (normal and build dependencies; a test of a pack moves no declaration).
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--offline", "--no-deps", "--format-version", "1"], cwd=root))
    top = Path(meta["workspace_root"])
    uses = {Path(p["manifest_path"]).parent: {Path(d["path"]) for d in p["dependencies"]
                                              if "path" in d and d["kind"] != "dev"}
            for p in meta["packages"]}
    todo = [folder for folder in uses if folder.parent == top / "packs"]
    seen = set()
    while todo:
        new = uses.get(todo.pop(), set()) - seen
        seen |= new
        todo += new
    return tuple(f"{folder.relative_to(top).as_posix()}/" for folder in seen
                 if folder.is_relative_to(top))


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
    paths = set()
    for tip, intent in zip(handins, intents):
        _require(isinstance(intent, dict), "expected intent map")
        for name, claim in intent.items():
            _require(re.fullmatch("pack-[a-z0-9-]+", name) and
                     (scratch.root / "packs" / name / "Cargo.toml").is_file(), "unknown pack")
            _require(claim in ("none", "adds", "changes"), "invalid intent")
        patch, changed = scratch.contribution(tip)
        paths.update(changed)
        # Use the parent blobs in the full-index patch for a three-way merge.
        # No branch, HEAD or cherry-pick state is needed in the caller.
        if patch:
            scratch.git("apply", "--index", "--3way", data=patch.encode())
            tree = scratch.git("write-tree").strip()
        steps.append((tree, intent))
    return tree, steps, paths


def _prepare(scratch, base, handins, intents):
    tree, steps, paths = _merge(scratch, base, handins, intents)
    # Look for includes on both sides, then locate the pin slots in the base.
    names = _affected(scratch.root, paths)
    scratch.checkout(base)
    names.update(_affected(scratch.root, paths))
    packs = {name: _Pack(scratch, name) for name in sorted(names)}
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


def _one_at_a_time():
    # Cargo names a scratch's crates by their paths inside the workspace, so two
    # merges that share a target folder would build over each other's crates.
    # Without a shared folder, each scratch builds into its own.
    target = os.environ.get("CARGO_TARGET_DIR", "")
    if not os.path.isabs(target):
        return contextlib.nullcontext()
    Path(target).mkdir(parents=True, exist_ok=True)
    lock = open(Path(target) / "lane-stamp.lock", "a")
    fcntl.flock(lock, fcntl.LOCK_EX)
    return lock


def prepare(base, ordered_handins, intents):
    """Return a replayable stamp and tree, or a conflict without a tree."""
    try:
        with _one_at_a_time(), tempfile.TemporaryDirectory() as folder:
            return _prepare(_Scratch(Path(folder)), base, ordered_handins, intents)
    except (ValueError, TypeError, OSError, subprocess.CalledProcessError) as error:
        return {"conflict": True, "reason": str(error)}

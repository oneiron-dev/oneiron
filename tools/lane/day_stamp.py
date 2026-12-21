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
import tomllib


_VERSION = re.compile(r"^pub const VERSION: Version = Version::new\((\d+), (\d+), (\d+)\);$", re.M)
_PIN = r"\d+\.\d+\.\d+ [0-9a-f]{64}"
_HOLDS = re.compile(
    r'declaration_pin::holds\(\s*&(\[crate::declaration\(\)\]|crate::declarations\(\)),'
    rf'\s*"({_PIN})",?\s*\);'
)
# The two forms of a caller pin: a named constant or the literal in the line check.
_CONST_SLOT = re.compile(r"\bconst\s+PIN(?:_LINE)?\s*:\s*&\s*(?:'static\s+)?str\s*=\s*(@+)\s*;")
_PENDING_VALUE = re.compile(r'"pending:(pack-[a-z0-9-]+)"')
_PIN_VALUE = re.compile(rf'"({_PIN})"')
_INLINE_COPY = re.compile(
    r"\blet\s+line\s*=\s*format!\([^;]*declaration\.content_hash\(\)[^;]*;\s*"
    r"assert_eq!\(\s*line,\s*(@+)"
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
_GUARD = re.compile(
    r"(?:#\s*\[[^\]]*\]\s*)*(?:pub(?:\s*\([^)]*\)\s*|\s+))?\bmod\s+(?:tests|declaration_pin)\s*;"
)
_INNER_CFG = re.compile(r"^[ \t]*#!\[\s*cfg(?:_attr)?\b[^\]]*\]", re.M)
_FN = re.compile(_ATTRS + r"(?:pub(?:\([a-z]+\))? )?fn\s+(\w+)", re.M)
_PIN_CONST = re.compile(rf'\bconst\s+(\w+)\s*:\s*&\s*(?:\'static\s+)?str\s*=\s*"{_PIN}"')
_INCLUDE = re.compile(r"\binclude(?:_str|_bytes)?\s*!\s*[(\[{]\s*")
_INCLUDE_PATH = re.compile(r'"([^"\\]*)"|r(#{0,255})"(.*?)"\2', re.S)
_OWN = re.compile(r"packs/(pack-[a-z0-9-]+)/.+")
# The workspace's own build files: a change to one can change every pack.
_BUILD = {"Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml"}
# The stock scaffold of a declaring pack at its birth: one starter VERSION.
_STARTER = ("0", "1", "0")
_CALLER_FILE = re.compile(r".+/tests/[^/]+\.rs")
_DECL_ONE = re.compile(r"\bpub\s+fn\s+declaration\s*\(\s*\)\s*->\s*Declaration\b")
_DECL_MANY = re.compile(r"\bpub\s+fn\s+declarations\s*\(\s*\)\s*->\s*Vec\s*<\s*Declaration\s*>")


def _require(condition, reason):
    if not condition:
        raise ValueError(reason)


def _at_crate_root(mask, start):
    before = mask[:start]
    return before.count("{") == before.count("}")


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

    def tree_paths(self, tree, prefix=""):
        args = ["ls-tree", "-r", "--name-only", "-z", tree]
        if prefix:
            args += ["--", prefix]
        return [path for path in self.git(*args).split("\0") if path]

    def show(self, tree, path):
        return self.git("show", f"{tree}:{path}")

    def contribution(self, commit):
        # Check protected inputs against the hand-in's *own* parent, even if an
        # edit would disappear when merged with the newer base.
        tip, parent = self.git("rev-list", "-1", "--parents", commit).split()
        _require(tip == commit, "not a commit")
        raw = self.git("diff-tree", "--no-renames", "-r", "-z", parent, tip).split("\0")[:-1]
        entries = []
        for entry, path in zip(raw[::2], raw[1::2]):
            old_mode, new_mode, before, after, _ = entry.removeprefix(":").split()
            entries.append((path, old_mode, new_mode, before, after))
        # A birth is a pack folder absent from the hand-in's own parent. Its
        # tip files are judged whole here; _merge also judges it against the
        # actual base and every earlier prefix.
        births = {}
        birth_slots = {}
        added_packs = {match[1] for path, old_mode, *_ in entries if old_mode == "000000"
                       for match in [_OWN.fullmatch(path)] if match}
        for name in sorted(added_packs):
            if self.tree_paths(parent, f"packs/{name}"):
                continue
            files = {path: (self.show(tip, path) if path == f"packs/{name}/Cargo.toml"
                             or (path.startswith(f"packs/{name}/src/") and path.endswith(".rs")) else "")
                     for path in self.tree_paths(tip, f"packs/{name}")}
            births[name] = _classify_birth(name, files)
            if births[name]:
                slots = [path for path, text in files.items()
                         if path.startswith(f"packs/{name}/src/") and path.endswith(".rs")
                         for _ in _VERSION.finditer(_code_mask(text))]
                if len(slots) == 1:
                    birth_slots[name] = slots[0]
        pending = []
        for path, old_mode, new_mode, before, after in entries:
            _require(not _LANDING.search(path), f"protected path: {path}")
            _require({old_mode, new_mode} <= {"000000", "100644", "100755"},
                     f"not a regular file: {path}")
            _require(old_mode == new_mode or "000000" in (old_mode, new_mode),
                     f"mode change: {path}")
            if path.endswith((".rs", "Cargo.toml")):
                before_text, after_text = self.blob(before), self.blob(after)
                match = _OWN.fullmatch(path)
                if match and match[1] in births and old_mode == "000000":
                    _birth_keeps_pins(path, match[1], after_text)
                else:
                    _keeps_pins(path, before_text, after_text)
                if path.endswith(".rs"):
                    pending.extend(_pending_in(path, before_text, after_text, old_mode == "000000"))
        patch = self.patch(parent, tip)
        protected = r"\bconst\s+VERSION\s*:\s*Version\b|declaration_pin::|^[-+]mod tests;\r?$|" + _PIN
        current = ""
        old_left = new_left = 0
        starter_seen = set()
        for line in patch.split("\n"):
            if not old_left and not new_left:
                hunk = re.match(r"@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@", line)
                if hunk:
                    old_left = int(hunk[2]) if hunk[2] is not None else 1
                    new_left = int(hunk[4]) if hunk[4] is not None else 1
                    continue
                if line.startswith("+++ b/"):
                    current = line[6:]
                elif line.startswith("+++ "):
                    current = ""
                continue
            if line.startswith("\\"):
                continue
            marker = line[:1]
            if marker == "-":
                old_left -= 1
            elif marker == "+":
                new_left -= 1
            elif marker == " ":
                old_left -= 1
                new_left -= 1
            else:
                raise ValueError("malformed patch")
            _require(old_left >= 0 and new_left >= 0, "malformed patch")
            if marker not in ("+", "-"):
                continue
            if marker == "+":
                match = _OWN.fullmatch(current)
                if match and match[1] in births:
                    # Only the single checked starter slot in src/ and the
                    # normal test link of a birth may carry these words.
                    # Every other such line still falls through below.
                    if (births[match[1]]
                            and line == "+pub const VERSION: Version = Version::new(0, 1, 0);"
                            and current == birth_slots.get(match[1])
                            and match[1] not in starter_seen):
                        starter_seen.add(match[1])
                        continue
                    if line == "+mod tests;" and current == f"packs/{match[1]}/src/lib.rs":
                        continue
            _require(not re.search(protected, line), "hand-edited version or pin")
        _require(old_left == 0 and new_left == 0, "malformed patch")
        return patch, raw[1::2], births, pending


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


def _guard_code(item):
    return re.sub(r"\]\s*", "] ", re.sub(r"\s+;", ";", " ".join(item.split()))).strip()


def _guarded(text, cargo=False):
    if cargo:
        return Counter(map(_code, _CARGO_TEST.findall(text)))
    text, code = _rust_views(text)
    pins = [m for m in _PIN_CONST.finditer(text) if code[m.start()] != "@"]
    items = [_code(m[0]) for m in pins]
    items.extend(
        _guard_code(text[m.start():m.end()])
        for m in _GUARD.finditer(code)
        if _at_crate_root(code, m.start()) or "declaration_pin" in code[m.start():m.end()]
    )
    items.extend(_code(item) for item in _pin_checks(text, code, [m[1] for m in pins]))
    if items:
        items.extend(_code(text[m.start():m.end()]) for m in _INNER_CFG.finditer(code))
    return Counter(items)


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


def _code_mask(text):
    # Comments become spaces and literals become @, at the same offsets, so a
    # slot found in the mask is a slot in the code at that place in the text.
    out, pos = [], 0
    while token := _TOKEN.search(text, pos):
        out.append(text[pos:token.start()])
        end = token.end()
        if token[0] == "/*":
            end = _balanced_end(text, end, _COMMENT, "/*")
        chunk = text[token.start():end]
        fill = " " if chunk.startswith("/") else "@"
        out.append("".join("\n" if char == "\n" else fill for char in chunk))
        pos = end
    out.append(text[pos:])
    return "".join(out)


def _manifest(text):
    try:
        data = tomllib.loads(text)
    except (ValueError, TypeError):
        return {}
    return data if isinstance(data, dict) else {}


def _manifest_name(text):
    package = _manifest(text).get("package", {})
    name = package.get("name", "") if isinstance(package, dict) else ""
    return name if isinstance(name, str) else ""


def _check_manifest(name, text, declaring=True):
    data = _manifest(text)
    package = data.get("package", {})
    _require(isinstance(package, dict) and package.get("name") == name,
             f"mismatched Cargo.toml: {name}")
    if declaring:
        for key in ("version", "edition"):
            value = package.get(key)
            _require(isinstance(value, dict) and value.get("workspace") is True,
                     f"partial birth: {name}")
        dependencies = data.get("dependencies", {})
        _require(isinstance(dependencies, dict) and "core-pack-api" in dependencies,
                 f"partial birth: {name}")


def _birth_keeps_pins(path, name, after):
    _require("\0" not in after, f"not a text edit: {path}")
    items = _guarded(after, path.endswith("Cargo.toml"))
    allowed = Counter({_guard_code("#[cfg(test)]\nmod tests;"): 1})
    if path == f"packs/{name}/src/lib.rs":
        _require(items in (Counter(), allowed), f"pin check: {path}")
    else:
        _require(not items, f"pin check: {path}")


def _active_pending(text):
    mask = _code_mask(text)
    found = []
    for match in _CONST_SLOT.finditer(mask):
        literal = _PENDING_VALUE.fullmatch(text[match.start(1):match.end(1)])
        if literal:
            found.append((text[match.start():match.end()], literal[1],
                          (match.start(1) + 1, match.end(1) - 1)))
    return found


def _active_copies(text):
    mask = _code_mask(text)
    found = []
    for pattern in (_CONST_SLOT, _INLINE_COPY):
        for match in pattern.finditer(mask):
            literal = _PIN_VALUE.fullmatch(text[match.start(1):match.end(1)])
            if literal:
                found.append((literal[1], (match.start(1) + 1, match.end(1) - 1)))
    return found


def _pending_in(path, before, after, is_new):
    was = [(item, target) for item, target, _ in _active_pending(before)]
    now = [(item, target) for item, target, _ in _active_pending(after)]
    _require(len(now) <= 1, f"ambiguous pin: {path}")
    if was == now:
        return []
    _require(is_new and not was and len(now) == 1, f"pin check: {path}")
    _require(_CALLER_FILE.fullmatch(path), f"pin check: {path}")
    return [(path, now[0][1])]


def _check_lib_guards(lib_mask, name):
    guard_matches = list(_GUARD.finditer(lib_mask))
    guards = [lib_mask[guard.start():guard.end()] for guard in guard_matches]
    _require(all("declaration_pin" not in guard for guard in guards), f"supplied pin: {name}")
    root_guards = [lib_mask[guard.start():guard.end()] for guard in guard_matches
                   if _at_crate_root(lib_mask, guard.start())]
    _require(len(root_guards) <= 1, f"ambiguous test module: {name}")
    if root_guards:
        _require(_guard_code(root_guards[0]) == _guard_code("#[cfg(test)]\nmod tests;"),
                 f"disabled test module: {name}")
    return bool(root_guards)


def _birth_info(name, files):
    prefix = f"packs/{name}/"
    src = {path: text for path, text in files.items()
           if path.startswith(prefix + "src/") and path.endswith(".rs")}
    masks = {path: _code_mask(text) for path, text in src.items()}
    slots, one, many, pin_words = [], 0, 0, False
    defined = []
    for path, mask in masks.items():
        slots.extend((path, version) for version in _VERSION.findall(mask))
        one += len(_DECL_ONE.findall(mask))
        many += len(_DECL_MANY.findall(mask))
        defined.extend((path, match) for match in _DECL_ONE.finditer(mask))
        defined.extend((path, match) for match in _DECL_MANY.finditer(mask))
        pin_words = pin_words or bool(re.search(r"\bdeclaration_pin\b", mask)) or "declaration_pin.rs" in mask
    if not (slots or one or many or pin_words):
        if prefix + "Cargo.toml" in files or src:
            _require(prefix + "Cargo.toml" in files and prefix + "src/lib.rs" in files,
                     f"partial birth: {name}")
            _check_manifest(name, files[prefix + "Cargo.toml"], declaring=False)
        return False
    _require(prefix + "Cargo.toml" in files and prefix + "src/lib.rs" in files,
             f"partial birth: {name}")
    _check_manifest(name, files[prefix + "Cargo.toml"])
    _require(prefix + "src/tests/mod.rs" not in files, f"ambiguous test module: {name}")
    _require(len(slots) == 1, f"ambiguous VERSION: {name}")
    [(slot_path, version)] = slots
    _require(version == _STARTER, f"invalid initial VERSION: {name}")
    slot_mask = masks[slot_path]
    [slot] = _VERSION.finditer(slot_mask)
    lines = slot_mask[:slot.start()].rstrip().splitlines()
    _require(not lines or not lines[-1].strip().startswith("#["), f"disabled VERSION: {name}")
    _require((one, many) in ((1, 0), (0, 1)), f"missing declaration: {name}")
    _require(not pin_words, f"supplied pin: {name}")
    [(defined_path, definition)] = defined
    defined_mask = masks[defined_path]
    lines = defined_mask[:definition.start()].rstrip().splitlines()
    _require(not lines or "#[cfg" not in lines[-1], f"disabled declaration: {name}")
    kind = "declaration" if one else "declarations"
    at_root = defined_path == prefix + "src/lib.rs" and (
        defined_mask[:definition.start()].count("{") == defined_mask[:definition.start()].count("}"))
    if not at_root:
        exported = False
        for statement in re.findall(r"\bpub\s+use\s+([^;]+);", masks[prefix + "src/lib.rs"]):
            exported = exported or bool(
                re.search(rf"(?:::|\{{|,)\s*{kind}\s*(?:,|\}}|$|\bas\b)", statement)
                or re.search(r"::\*\s*$", statement.strip()))
        _require(exported, f"missing declaration: {name}")
    lib_mask = masks[prefix + "src/lib.rs"]
    for inner in _INNER_CFG.finditer(lib_mask):
        _require("any()" not in inner[0], f"disabled pack: {name}")
    _check_lib_guards(lib_mask, name)
    tests = prefix + "src/tests.rs"
    if tests in masks:
        for inner in _INNER_CFG.finditer(masks[tests]):
            _require("any()" not in inner[0], f"disabled tests: {name}")
    return True


def _classify_birth(name, files):
    return _birth_info(name, files)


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
            matches = [span for pin, span in _active_copies(text) if pin == self.pin]
            if matches:
                _require(len(matches) == 1, f"ambiguous pin: {path}")
                _require(path not in callers, f"ambiguous pin: {path}")
                scratch.stage(file, _replace(text, matches[0], line))
                callers[path] = line


class _BornPack:
    """Locate a declaring pack on the prefix that creates it, not on the base."""

    def __init__(self, scratch, name):
        self.name = name
        folder = scratch.root / "packs" / name
        files = {}
        for path in folder.rglob("*"):
            if not path.is_file():
                continue
            relative = path.relative_to(scratch.root).as_posix()
            relevant = relative == f"packs/{name}/Cargo.toml" or (
                relative.startswith(f"packs/{name}/src/") and relative.endswith(".rs"))
            files[relative] = path.read_text() if relevant else ""
        _require(_birth_info(name, files), f"missing declaration: {name}")
        src = folder / "src"
        self.lib = src / "lib.rs"
        self.tests = src / "tests.rs"
        masks = {path: _code_mask(path.read_text()) for path in src.rglob("*.rs")}
        one = sum(len(_DECL_ONE.findall(mask)) for mask in masks.values())
        self.expression = "[crate::declaration()]" if one else "crate::declarations()"
        self.slots = [(path, version) for path, mask in masks.items()
                      for version in _VERSION.findall(mask)]
        [(self._slot, version)] = self.slots
        self.version = tuple(map(int, version))
        # No pin has been written yet. The probe checks a pin only on the
        # base stage, which a born pack never joins; this line is never held.
        self.pin = f"{'.'.join(version)} {'0' * 64}"

    def bump(self, scratch, delta):
        major, minor, patch = self.version
        if delta == "adds":
            patch += 1
        else:
            minor, patch = minor + 1, 0
        text = scratch.indexed(self._slot)
        version = f"{major}, {minor}, {patch}"
        matches = list(_VERSION.finditer(_code_mask(text)))
        _require(len(matches) == 1, f"missing VERSION: {self.name}")
        new = _replace(text, matches[0].span(),
                       f"pub const VERSION: Version = Version::new({version});")
        scratch.stage(self._slot, new)
        return f"{major}.{minor}.{patch}"

    def generate(self, scratch, line):
        _require(not (self.tests.parent / "tests" / "mod.rs").exists(),
                 f"ambiguous test module: {self.name}")
        try:
            text = scratch.indexed(self.tests)
        except subprocess.CalledProcessError:
            text = ""
        mask = _code_mask(text)
        _require(not re.search(r"\bdeclaration_pin\b", mask), f"supplied pin: {self.name}")
        _require("declaration_pin.rs" not in mask, f"supplied pin: {self.name}")
        for inner in _INNER_CFG.finditer(mask):
            _require("any()" not in inner[0], f"disabled tests: {self.name}")
        if text and not text.endswith("\n"):
            text += "\n"
        if text:
            text += "\n"
        text += (
            "/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).\n"
            "/// A changed declaration fails here: raise VERSION, then pin again.\n"
            "#[test]\n"
            "fn declaration_pin() {\n"
            f"    declaration_pin::holds(&{self.expression}, \"{line}\");\n"
            "}\n"
            "\n"
            '#[path = "../../declaration_pin.rs"]\n'
            "mod declaration_pin;\n"
        )
        scratch.stage(self.tests, text)
        lib_text = scratch.indexed(self.lib)
        lib_mask = _code_mask(lib_text)
        if _check_lib_guards(lib_mask, self.name):
            return
        if lib_text and not lib_text.endswith("\n"):
            lib_text += "\n"
        if lib_text:
            lib_text += "\n"
        scratch.stage(self.lib, lib_text + "#[cfg(test)]\nmod tests;\n")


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
    (folder / "src").mkdir(parents=True, exist_ok=True)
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
    for path, text in [(folder / "Cargo.toml", manifest), (folder / "src/main.rs", source + "}\n")]:
        if not path.exists() or path.read_text() != text:
            path.write_text(text)


def _measure(root, packs, stage):
    if not packs:
        return {}
    _install_probe(root, packs)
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


def _stamp(scratch, packs, born, pending, original, merged):
    all_packs = {**packs, **born}
    versions = {}
    for name, pack in all_packs.items():
        delta = _delta(original[name], merged[name])
        if delta != "none":
            versions[name] = pack.bump(scratch, delta)
    if not versions and not born:
        _require(not pending, "pending pin without a birth")
        return {}

    # Rebuild with the new VERSION rather than assuming it only appears in
    # the version field. Refuse a stamp that itself changes the public shape.
    stamped = _measure(scratch.root, all_packs, "stamp")
    callers = {}
    for name, (pin, declarations) in stamped.items():
        old_pin, old = merged[name]
        _require(pin.split()[0] == versions.get(name, old_pin.split()[0]), "VERSION did not take")
        for d, previous in zip(declarations, old, strict=True):
            _require(dict(d, version=previous["version"]) == previous, "version-dependent shape")
        if name in born:
            born[name].generate(scratch, pin)
        elif name in versions:
            packs[name].repin(scratch, pin, callers)
    _finish_pending(scratch, born, pending, stamped, callers)
    return callers


def _finish_pending(scratch, born, pending, stamped, callers):
    # The reservations in the final index are exactly the ones the hand-ins
    # were allowed to make: none smuggled in, none taken away by a later one.
    recorded = {}
    for path, target in pending:
        _require(target in born, f"pending pin for no birth: {path}")
        _require(path not in recorded, f"ambiguous pin: {path}")
        recorded[path] = target
    grep = subprocess.run(["git", "grep", "--cached", "-lzF", "pending:pack-", "--", "*.rs"],
                          cwd=scratch.root, env=scratch.env, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE)
    _require(grep.returncode in (0, 1), "pending pin scan failed")
    for relative in [path for path in grep.stdout.decode().split("\0") if path]:
        text = scratch.indexed(scratch.root / relative)
        for _, target, _ in _active_pending(text):
            _require(recorded.get(relative) == target, f"unrecorded pending pin: {relative}")
    for path, target in sorted(recorded.items()):
        pin = stamped[target][0]
        file = scratch.root / path
        text = scratch.indexed(file)
        slots = _active_pending(text)
        _require(len(slots) == 1, f"ambiguous pin: {path}")
        [(_, found, span)] = slots
        _require(found == target, f"pending pin: {path}")
        _require(path not in callers, f"ambiguous pin: {path}")
        # Replace just the reserved value, inside its quotes.
        scratch.stage(file, _replace(text, span, pin))
        callers[path] = pin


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
    born = set()
    pending = []
    for tip, intent in zip(handins, intents):
        _require(isinstance(intent, dict), "expected intent map")
        for name, claim in intent.items():
            _require(re.fullmatch("pack-[a-z0-9-]+", name), "unknown pack")
            _require(claim in ("none", "adds", "changes"), "invalid intent")
        patch, changed, births, reserved = scratch.contribution(tip)
        for name, declaring in births.items():
            _require(not scratch.tree_paths(tree, f"packs/{name}"),
                     f"colliding birth: {name}")
            _require(name not in born, f"colliding birth: {name}")
            if declaring:
                _require(intent.get(name) == "adds", f"missing intent: {name} (adds)")
                born.add(name)
        for name in intent:
            _require(name in births or scratch.tree_paths(tree, f"packs/{name}/Cargo.toml"),
                     "unknown pack")
        for path, target in reserved:
            _require(births.get(target), f"pending pin for no birth: {path}")
            _require(path not in paths, f"pin check: {path}")
            _require(not scratch.tree_paths(base, path), f"pin check: {path}")
        paths.update(changed)
        pending.extend(reserved)
        # Use the parent blobs in the full-index patch for a three-way merge.
        # No branch, HEAD or cherry-pick state is needed in the caller.
        if patch:
            scratch.git("apply", "--index", "--3way", data=patch.encode())
            tree = scratch.git("write-tree").strip()
        steps.append((tree, intent, births))
    return tree, steps, paths, pending

def _prove_version_slots(scratch, packs):
    if not packs:
        return
    for name in sorted(packs):
        pack = packs[name]
        original = pack._slot.read_text()
        try:
            matches = list(_VERSION.finditer(_code_mask(original)))
            _require(len(matches) == 1, f"missing VERSION: {name}")
            bumped = _replace(
                original, matches[0].span(),
                "pub const VERSION: Version = Version::new(0, 1, 1);",
            )
            pack._slot.write_text(bumped)
            probed = _measure(scratch.root, {name: pack}, "merge")
            _require(probed[name][0].split()[0] == "0.1.1",
                     f"unused VERSION: {name}")
        finally:
            pack._slot.write_text(original)


def _prepare(scratch, base, handins, intents):
    tree, steps, paths, pending = _merge(scratch, base, handins, intents)
    # Look for includes on both sides, then locate the pin slots in the base.
    # A pack born on the way is located on its creating prefix instead; it
    # has no slot in the base to find, and a broken base pack is never
    # skipped over to reach it.
    names = _affected(scratch.root, paths)
    scratch.checkout(base)
    names.update(_affected(scratch.root, paths))
    born_names = {name for _, _, births in steps for name, declaring in births.items() if declaring}
    existing = {}
    for name in sorted(names):
        if scratch.tree_paths(base, f"packs/{name}/Cargo.toml"):
            existing[name] = _Pack(scratch, name)
        else:
            _require(name in born_names, f"unregistered birth: {name}")
    _require(not (born_names & existing.keys()), "colliding birth")
    original = current = _measure(scratch.root, existing, "base")
    born = {}
    # Judge every prefix. A later hand-in cannot authorize or hide a delta
    # introduced by an earlier one. But bump only once, from each pack's
    # first measurement (the base, or its birth) to the final prefix.
    for prefix, intent, births in steps:
        scratch.checkout(prefix)
        creating = set()
        for name, declaring in births.items():
            if not declaring:
                continue
            _require(name not in born, f"colliding birth: {name}")
            born[name] = _BornPack(scratch, name)
            creating.add(name)
        active = {**existing, **born}
        previous, current = current, _measure(scratch.root, active, "merge")
        for name in creating:
            _require(current[name][0].split()[0] == ".".join(_STARTER),
                     f"invalid initial VERSION: {name}")
            original[name] = current[name]
        _prove_version_slots(scratch, {name: born[name] for name in creating})
        for name in active.keys() | intent.keys():
            if name in creating:
                delta = "adds"
            elif name in active and name in previous:
                delta = _delta(previous[name], current[name])
            elif name in active:
                delta = "adds"
            else:
                delta = "none"
            _require(intent.get(name, "none") == delta, f"inconsistent intent: {name} ({delta})")

    if not steps:
        current = original
    callers = _stamp(scratch, existing, born, pending, original, current)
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

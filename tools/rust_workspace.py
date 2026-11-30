"""Reading a Cargo workspace of the trial core: its members and the code of its Rust sources.

Shared by the tools in this folder. It is a module, not a command: it takes no arguments and has
no exit codes. Python 3.11 or newer, the standard library only. The tools run as `python3 -I tools/<tool>.py`; `-I` drops the script's
folder from the import path, so each tool puts this folder back by its own absolute path before
it imports this module.

What it gives:
- `Workspace(root)`: the members (package name, folder, dependencies by kind) read from the
  manifests with `tomllib`, and every Rust source file under the member folders.
- `mask_rust(text, keep_strings)`: the text with comments (and, unless kept, the inside of string
  and character literals) replaced by spaces. Lengths and line breaks are kept, so an offset or a
  line number in the masked text is the same in the original.
- The test parts of a file: items under `#[cfg(test)]` (or a cfg that is false whenever `test`
  is false, such as `all(test, ...)`), files that such an attribute pulls in with `mod x;`, files
  named `tests*.rs`, and files under a `tests/`, `benches/` or `examples/` folder of a member.

Limits (the same for every tool that uses it): it reads text, not the compiler's view. A macro
that generates items, a `#[cfg]` on a `use` that hides a name, `include!`, and a module whose
`#[path]` points outside its member are not followed. `cfg(any(test, feature = "x"))` counts as
code that ships, because a feature can switch it on outside tests.
"""

from __future__ import annotations

import bisect
import fnmatch
import re
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

IDENTIFIER_CHARS = frozenset("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_")
RAW_STRING_START = re.compile(r'(?:b|c)?r(#*)"')
SKIPPED_FOLDER_NAMES = frozenset({"target", ".git", "node_modules"})
TEST_FOLDER_NAMES = frozenset({"tests", "benches", "examples"})
ITEM_KEYWORDS = frozenset(
    {"fn", "mod", "impl", "struct", "enum", "union", "use", "const", "static", "type", "trait",
     "macro_rules", "pub", "unsafe", "extern", "async", "crate"}
)


# ---------------------------------------------------------------------------------------------
# Masking of comments and literals
# ---------------------------------------------------------------------------------------------

def _scan_quoted(text: str, start: int) -> int:
    """Index after the closing quote of a string whose content starts at `start`."""
    n = len(text)
    i = start
    while i < n:
        ch = text[i]
        if ch == "\\":
            i += 2
            continue
        if ch == '"':
            return i + 1
        i += 1
    return n


def _scan_char_literal(text: str, quote: int) -> int | None:
    """Index after a character literal that starts at `quote`, or None for a lifetime or label."""
    n = len(text)
    if quote + 1 < n and text[quote + 1] == "\\":
        close = text.find("'", quote + 3)
        if close != -1 and close - quote <= 12 and "\n" not in text[quote:close]:
            return close + 1
        return None
    if quote + 2 < n and text[quote + 2] == "'" and text[quote + 1] != "\n":
        return quote + 3
    return None


def mask_rust(text: str, keep_strings: bool = False) -> str:
    """Replace comments, and unless `keep_strings` the inside of string literals, with spaces.

    Character literals are always blanked inside, so that a `'{'` cannot unbalance braces.
    """
    out = list(text)
    n = len(text)

    def blank(a: int, b: int) -> None:
        for k in range(a, min(b, n)):
            if out[k] != "\n":
                out[k] = " "

    i = 0
    while i < n:
        ch = text[i]
        if ch == "/" and i + 1 < n:
            nxt = text[i + 1]
            if nxt == "/":
                end = text.find("\n", i)
                end = n if end == -1 else end
                blank(i, end)
                i = end
                continue
            if nxt == "*":
                depth = 1
                j = i + 2
                while j < n and depth:
                    if text.startswith("/*", j):
                        depth += 1
                        j += 2
                    elif text.startswith("*/", j):
                        depth -= 1
                        j += 2
                    else:
                        j += 1
                blank(i, j)
                i = j
                continue
        if ch in "rbc" and (i == 0 or text[i - 1] not in IDENTIFIER_CHARS):
            raw = RAW_STRING_START.match(text, i)
            if raw:
                closing = '"' + raw.group(1)
                end = text.find(closing, raw.end())
                end = n if end == -1 else end
                if not keep_strings:
                    blank(raw.end(), end)
                i = min(n, end + len(closing))
                continue
            if ch in "bc" and i + 1 < n and text[i + 1] == '"':
                end = _scan_quoted(text, i + 2)
                if not keep_strings:
                    blank(i + 2, end - 1)
                i = end
                continue
            if ch == "b" and i + 1 < n and text[i + 1] == "'":
                end = _scan_char_literal(text, i + 1)
                if end is not None:
                    blank(i + 2, end - 1)
                    i = end
                    continue
        if ch == '"':
            end = _scan_quoted(text, i + 1)
            if not keep_strings:
                blank(i + 1, end - 1)
            i = end
            continue
        if ch == "'":
            end = _scan_char_literal(text, i)
            if end is not None:
                blank(i + 1, end - 1)
                i = end
                continue
        i += 1
    return "".join(out)


# ---------------------------------------------------------------------------------------------
# Structure: brackets, attributes, items
# ---------------------------------------------------------------------------------------------

def matching_close(code: str, open_index: int) -> int:
    """Index of the bracket that closes the one at `open_index` (in masked code), or len-1."""
    pairs = {"{": "}", "(": ")", "[": "]"}
    opener = code[open_index]
    closer = pairs[opener]
    depth = 0
    for k in range(open_index, len(code)):
        c = code[k]
        if c == opener:
            depth += 1
        elif c == closer:
            depth -= 1
            if depth == 0:
                return k
    return len(code) - 1


def _skip_space(code: str, i: int) -> int:
    n = len(code)
    while i < n and code[i].isspace():
        i += 1
    return i


def item_end(code: str, start: int) -> int:
    """End offset (exclusive) of the item or field that begins at `start` (after its attributes).

    Further attributes are skipped. The item ends at a `;` or after a balanced `{...}` at depth
    zero; a field or variant (no item keyword first) also ends at a `,` or at the enclosing `}`.
    """
    n = len(code)
    i = _skip_space(code, start)
    while i < n and code[i] == "#":
        j = _skip_space(code, i + 1)
        if j < n and code[j] == "!":
            j = _skip_space(code, j + 1)
        if j < n and code[j] == "[":
            i = _skip_space(code, matching_close(code, j) + 1)
        else:
            break
    word = re.match(r"[A-Za-z_][A-Za-z0-9_]*", code[i:i + 40])
    is_item = bool(word and word.group(0) in ITEM_KEYWORDS)
    depth = 0
    while i < n:
        c = code[i]
        if c in "([":
            depth += 1
        elif c in ")]":
            depth -= 1
        elif depth == 0 and c == ";":
            return i + 1
        elif depth == 0 and c == "{":
            return matching_close(code, i) + 1
        elif depth == 0 and not is_item and c == ",":
            return i + 1
        elif depth <= 0 and c == "}":
            return i
        i += 1
    return n


_CFG_TOKEN = re.compile(r'\s*(?:(?P<ident>[A-Za-z_][A-Za-z0-9_]*)|(?P<str>"[^"]*")|(?P<sym>[(),=]))')


def cfg_is_test_only(predicate: str) -> bool:
    """True when the cfg predicate is false whenever `test` is false (three-valued logic)."""
    tokens: list[str] = []
    pos = 0
    while pos < len(predicate):
        m = _CFG_TOKEN.match(predicate, pos)
        if not m or m.end() == pos:
            if predicate[pos:].strip() == "":
                break
            return False
        tokens.append(m.group("ident") or m.group("str") or m.group("sym"))
        pos = m.end()
    index = 0

    def parse() -> bool | None:
        nonlocal index
        if index >= len(tokens):
            return None
        tok = tokens[index]
        index += 1
        if tok in ("all", "any", "not") and index < len(tokens) and tokens[index] == "(":
            index += 1
            values: list[bool | None] = []
            while index < len(tokens) and tokens[index] != ")":
                values.append(parse())
                if index < len(tokens) and tokens[index] == ",":
                    index += 1
            index += 1
            if tok == "not":
                v = values[0] if values else None
                return None if v is None else not v
            if tok == "all":
                if any(v is False for v in values):
                    return False
                return True if all(v is True for v in values) else None
            if any(v is True for v in values):
                return True
            return False if all(v is False for v in values) else None
        if index < len(tokens) and tokens[index] == "=":
            index += 2
            return None
        return False if tok == "test" else None

    return parse() is False


_CFG_ATTRIBUTE = re.compile(r"#\s*(!?)\s*\[\s*cfg\s*\(")


def test_spans(code: str) -> tuple[bool, list[tuple[int, int]]]:
    """(whole file is test-only, spans of test-only items) in masked code."""
    whole = False
    spans: list[tuple[int, int]] = []
    for m in _CFG_ATTRIBUTE.finditer(code):
        bracket = code.index("[", m.start())
        close = matching_close(code, bracket)
        inner = code[bracket + 1:close].strip()
        predicate = inner[len("cfg"):].strip()
        if predicate.startswith("(") and predicate.endswith(")"):
            predicate = predicate[1:-1]
        if not cfg_is_test_only(predicate):
            continue
        if m.group(1) == "!":
            whole = True
            continue
        spans.append((m.start(), item_end(code, close + 1)))
    return whole, spans


_MOD_DECLARATION = re.compile(r"\bmod\s+(?:r#)?([A-Za-z_][A-Za-z0-9_]*)\s*;")
_PATH_ATTRIBUTE = re.compile(r'#\s*\[\s*path\s*=\s*"([^"]*)"\s*\]')


def module_folder(path: Path) -> Path:
    """The folder where the sub-modules of the module in `path` live."""
    if path.name in ("lib.rs", "main.rs", "mod.rs"):
        return path.parent
    return path.parent / path.stem


# ---------------------------------------------------------------------------------------------
# Files and members
# ---------------------------------------------------------------------------------------------

@dataclass
class Dependency:
    package: str           # the package name (after `package = ...` renames)
    name_in_code: str      # the crate name the code uses (`core_store`)
    kind: str              # "normal", "dev" or "build"
    optional: bool = False
    target: str | None = None


@dataclass
class Member:
    name: str
    folder: Path
    manifest: Path
    dependencies: list[Dependency] = field(default_factory=list)

    @property
    def is_core(self) -> bool:
        return self.name.startswith("core-")

    @property
    def is_pack(self) -> bool:
        return self.name.startswith("pack-")


@dataclass
class RustFile:
    path: Path
    relative: str
    member: Member | None
    text: str
    code: str                 # comments and literals masked
    code_with_strings: str    # comments masked, string literals kept
    line_starts: list[int]
    test_file_reason: str | None = None
    test_spans: list[tuple[int, int]] = field(default_factory=list)
    declared_under_cfg_test: bool = False
    declared_without_cfg_test: str | None = None   # "file:line" of a plain `mod x;` naming it
    _test_line_cache: list[bool] | None = None

    def line_of(self, offset: int) -> int:
        return bisect.bisect_right(self.line_starts, offset)

    @property
    def is_test_file(self) -> bool:
        return self.test_file_reason is not None

    def test_lines(self) -> list[bool]:
        """Index 1..n: True when the line is test-only code."""
        if self._test_line_cache is None:
            count = len(self.line_starts)
            flags = [self.is_test_file] * (count + 1)
            if not self.is_test_file:
                for a, b in self.test_spans:
                    for line in range(self.line_of(a), self.line_of(max(a, b - 1)) + 1):
                        flags[line] = True
            self._test_line_cache = flags
        return self._test_line_cache

    def is_test_offset(self, offset: int) -> bool:
        return self.test_lines()[self.line_of(offset)]

    def lines(self, which: str = "text") -> list[str]:
        source = {"text": self.text, "code": self.code, "code_with_strings": self.code_with_strings}[which]
        return source.split("\n")


def _dependency_tables(manifest: dict) -> list[tuple[str, dict, str | None]]:
    tables = []
    for key, kind in (("dependencies", "normal"), ("dev-dependencies", "dev"), ("build-dependencies", "build")):
        if isinstance(manifest.get(key), dict):
            tables.append((kind, manifest[key], None))
    for target, body in (manifest.get("target") or {}).items():
        for key, kind in (("dependencies", "normal"), ("dev-dependencies", "dev"), ("build-dependencies", "build")):
            if isinstance(body, dict) and isinstance(body.get(key), dict):
                tables.append((kind, body[key], target))
    return tables


def read_member(manifest_path: Path, workspace_dependencies: dict) -> Member | None:
    data = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    package = data.get("package")
    if not isinstance(package, dict) or "name" not in package:
        return None
    member = Member(name=package["name"], folder=manifest_path.parent, manifest=manifest_path)
    for kind, table, target in _dependency_tables(data):
        for key, spec in table.items():
            real = key
            optional = False
            if isinstance(spec, dict):
                if spec.get("workspace") and isinstance(workspace_dependencies.get(key), dict):
                    real = workspace_dependencies[key].get("package", key)
                real = spec.get("package", real)
                optional = bool(spec.get("optional", False))
            member.dependencies.append(
                Dependency(package=real, name_in_code=key.replace("-", "_"), kind=kind,
                           optional=optional, target=target)
            )
    return member


class Workspace:
    def __init__(self, root: Path):
        self.root = root.resolve()
        manifest = self.root / "Cargo.toml"
        if not manifest.is_file():
            raise SystemExit(f"error: no Cargo.toml in {self.root}")
        data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        workspace = data.get("workspace")
        if not isinstance(workspace, dict):
            raise SystemExit(f"error: {manifest} has no [workspace] table")
        self.workspace_dependencies = workspace.get("dependencies") or {}
        excluded = [str((self.root / e).resolve()) for e in workspace.get("exclude", [])]
        folders: list[Path] = []
        for pattern in workspace.get("members", []):
            for folder in sorted(self.root.glob(pattern)):
                if (folder / "Cargo.toml").is_file() and not any(
                    str(folder.resolve()).startswith(e) for e in excluded
                ):
                    folders.append(folder.resolve())
        if isinstance(data.get("package"), dict):
            folders.append(self.root)
        self.members: list[Member] = []
        self.member_errors: list[str] = []
        for folder in dict.fromkeys(folders):
            try:
                member = read_member(folder / "Cargo.toml", self.workspace_dependencies)
            except (tomllib.TOMLDecodeError, OSError) as error:
                self.member_errors.append(f"{folder / 'Cargo.toml'}: {error}")
                continue
            if member:
                self.members.append(member)
        self.members.sort(key=lambda m: str(m.folder))
        self._files: list[RustFile] | None = None

    def member(self, name: str) -> Member | None:
        return next((m for m in self.members if m.name == name), None)

    def member_of(self, path: Path) -> Member | None:
        best = None
        for m in self.members:
            if m.folder == self.root and best is not None:
                continue
            if path == m.folder or m.folder in path.parents:
                if best is None or len(str(m.folder)) > len(str(best.folder)):
                    best = m
        return best

    def relative(self, path: Path) -> str:
        try:
            return str(path.resolve().relative_to(self.root))
        except ValueError:
            return str(path)

    def walk(self, top: Path, suffixes: tuple[str, ...] | None = None):
        """Files under `top`, skipping `target/`, `.git/` and other hidden folders."""
        if not top.exists():
            return
        if top.is_file():
            yield top
            return
        for entry in sorted(top.iterdir()):
            if entry.is_dir():
                if entry.name in SKIPPED_FOLDER_NAMES or entry.name.startswith("."):
                    continue
                yield from self.walk(entry, suffixes)
            elif entry.is_file() and (suffixes is None or entry.name.endswith(suffixes)):
                yield entry

    def rust_files(self) -> list[RustFile]:
        if self._files is not None:
            return self._files
        files: list[RustFile] = []
        seen: set[Path] = set()
        for m in self.members:
            for path in self.walk(m.folder, (".rs",)):
                path = path.resolve()
                if path in seen or self.member_of(path) is not m:
                    continue
                seen.add(path)
                text = path.read_text(encoding="utf-8", errors="replace")
                code = mask_rust(text)
                starts = [0] + [k + 1 for k, c in enumerate(text) if c == "\n"]
                rf = RustFile(path=path, relative=self.relative(path), member=m, text=text, code=code,
                              code_with_strings=mask_rust(text, keep_strings=True), line_starts=starts)
                inside = path.relative_to(m.folder).parts
                if any(part in TEST_FOLDER_NAMES for part in inside[:-1]):
                    rf.test_file_reason = "in a tests/, benches/ or examples/ folder"
                elif re.fullmatch(r"tests.*\.rs", path.name):
                    rf.test_file_reason = "named tests*.rs"
                whole, spans = test_spans(code)
                if whole:
                    rf.test_file_reason = rf.test_file_reason or "#![cfg(test)] at its head"
                rf.test_spans = spans
                files.append(rf)
        by_path = {f.path: f for f in files}

        def declared_file(f: RustFile, mod: re.Match) -> RustFile | None:
            head_start = max(f.code.rfind(";", 0, mod.start()), f.code.rfind("}", 0, mod.start())) + 1
            path_attr = _PATH_ATTRIBUTE.search(f.code_with_strings, head_start, mod.start())
            if path_attr:
                candidates = [f.path.parent / path_attr.group(1)]
            else:
                folder = module_folder(f.path)
                candidates = [folder / f"{mod.group(1)}.rs", folder / mod.group(1) / "mod.rs"]
            for target in candidates:
                found = by_path.get(target.resolve())
                if found is not None:
                    return found
            return None

        # A `#[cfg(test)] mod x;` makes the file of `x`, and every file under its folder, test code.
        changed = True
        while changed:
            changed = False
            for f in files:
                for a, b in f.test_spans + ([(0, len(f.code))] if f.is_test_file else []):
                    for mod in _MOD_DECLARATION.finditer(f.code, a, b):
                        target_file = declared_file(f, mod)
                        if target_file is None:
                            continue
                        target_file.declared_under_cfg_test = True
                        reason = f"pulled in by #[cfg(test)] mod {mod.group(1)} in {f.relative}"
                        under = module_folder(target_file.path)
                        for other in files:
                            if other is target_file or (under in other.path.parents and other.member is f.member):
                                if not other.is_test_file:
                                    other.test_file_reason = reason
                                    other._test_line_cache = None
                                    changed = True
        # A file named tests*.rs that a plain `mod x;` pulls into the crate ships with it.
        for f in files:
            if f.is_test_file:
                continue
            for mod in _MOD_DECLARATION.finditer(f.code):
                if f.is_test_offset(mod.start()):
                    continue
                target_file = declared_file(f, mod)
                if target_file is not None and not target_file.declared_under_cfg_test:
                    target_file.declared_without_cfg_test = f"{f.relative}:{f.line_of(mod.start())}"
        self._files = files
        return files


def fnmatch_any(name: str, patterns) -> bool:
    return any(fnmatch.fnmatchcase(name, p) for p in patterns)


def default_workspace_root(script: str) -> Path:
    """The workspace that holds the tools folder of `script` (its parent folder)."""
    return Path(script).resolve().parent.parent

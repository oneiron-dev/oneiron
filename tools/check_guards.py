#!/usr/bin/env python3
"""Break-to-prove verifier for Five-Loss Guard Lists in Cargo workspace crates.

What it does
  Each crate may document its five-loss guarantees in `<crate>/NOTES.md` under a
  `## Five-Loss Guard List` section with bullets of the form:

      - **<loss>**: <guarantee>. Guard: `<module::path::test>` or `tests/<file>.rs::<test>`[ (in `<other crate>`)]. Break: in `<file>`, [`<function>`, ]`<old>` becomes `<new>` / the line `<old>` is deleted / the arm `<old>` is deleted.

  This program proves each guard in a throwaway copy of the workspace (never mutating the
  shipped tree):
  1. Named guard MUST be red: runs the specific named guard test (`--exact --include-ignored`)
     and verifies it is `ok` on the plain tree and `FAILED` under its break. An unrelated test
     failing is never counted as catching a break.
  2. Repeats (`--repeats N`, default 1; `--repeats 3` when entering or renewing a line): under
     its break the named guard must be red N of N times.
  3. Combined one-build switch (with automatic isolated fallback): compiles eligible breaks
     of a crate behind one environment-variable switch (`ONEIRON_GUARD_BREAK=<id>`) in a
     single Cargo build (`--no-run` + direct test binary invocation), then checks plain (env
     unset) and each switched break without recompiling. Breaks that cannot safely go into the
     combined switch (`const fn`, `const`/`static`/item edits, match arm deletions, overlapping
     spans, `env_clear()` subprocess guards, or any break that fails to compile in the combined
     copy) automatically fall back to isolated one-by-one break-and-test passes.
  4. `--list` (~1 s, no Cargo): prints every listed guarantee and verifies every break still
     applies cleanly in its source file; exits 0 iff 0 breaks are stale.
  5. Slow guards marked `#[ignore]`: always passes `--include-ignored` when running guard tests
     so slow guards stay out of everyday `cargo test` yet are still proved plain-green and
     break-red here.

Arguments
  <crate> [<crate> ...]             One or more workspace crate names (or crate paths)
  --all                             Check every workspace crate with a Five-Loss Guard List
  --only SUBSTRING                  Keep only entries whose line contains SUBSTRING
  --list                            List guarantees and check breaks without invoking Cargo
  --repeats N                       Required red runs per break (default: 1)
  --one-by-one                      Disable the combined switch build (run every break alone)
  --self-test                       Run built-in unit tests (no Cargo)
  --prove-contract SMALL LARGE      Prove contract assertions (a), (b), (c) in throwaway copies
  --workspace PATH                  Workspace root (default: parent folder of this script)
  --target-dir PATH                 Cargo target dir (default: CHECK_GUARDS_TARGET >
                                    CARGO_TARGET_DIR > <workspace>/target)
  --verbose, -v                     Show extra diagnostic details

Exit codes
  0  all checks passed (or all breaks valid for --list)
  1  one or more guards failed, breaks were stale, or contract proof failed
  2  bad arguments or workspace error
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
from dataclasses import dataclass, field
from functools import cached_property
from pathlib import Path


# Cargo fingerprints can match across copies of a workspace. A broken build
# must never supply a "fresh" binary to an ordinary cargo test.
GUARD_CARGO = ("cargo", "test", "--config", 'profile.guards.inherits="test"', "--profile", "guards")
ENV_SWITCH = "ONEIRON_GUARD_BREAK"
ENV_IN_PLACE_COPY = "CHECK_GUARDS_IN_PLACE_COPY"
DYLIB_VAR = {"darwin": "DYLD_FALLBACK_LIBRARY_PATH", "win32": "PATH"}.get(
    sys.platform, "LD_LIBRARY_PATH"
)
SKIP_COPY_DIRS = frozenset({".git", "target", "node_modules", ".pruned_tests"})
IDENTIFIER_CHARS = frozenset(
    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_"
)
RAW_STRING_START = re.compile(r'(?:b|c)?r(#*)"')

SECTION_RE = re.compile(r"^##+\s+Five-Loss Guard List\b.*$", re.MULTILINE)
NEXT_SECTION_RE = re.compile(r"^##\s+", re.MULTILINE)
BULLET_RE = re.compile(
    r"^-\s+\*\*([^*]+)\*\*:\s*(.+?)\s+Guard:\s*`([^`]+)`"
    r"(?:\s*\(in\s+`([^`]+)`\))?\.\s*Break:\s*(.+?)\.?$"
)
BREAK_REPLACE_RE = re.compile(
    r"^in\s+`([^`]+)`\s*,\s*(?:`([^`]+)`\s*,\s*)?`(.+?)`\s+becomes\s+`(.*)`$"
)
BREAK_DELETE_RE = re.compile(
    r"^in\s+`([^`]+)`\s*,\s*(?:`([^`]+)`\s*,\s*)?the\s+(line|arm)\s+`(.+)`\s+is\s+deleted$"
)
TEST_RESULT_RE = re.compile(
    r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored"
)


# ---------------------------------------------------------------------------
# Data structures
# ---------------------------------------------------------------------------

@dataclass
class MemberInfo:
    name: str
    rel_dir: str
    abs_dir: Path
    manifest: Path
    version: str
    cargo_toml: dict


@dataclass
class GuardEntry:
    crate: str
    notes_rel: str
    line_no: int
    index: int
    loss: str
    guarantee: str
    guard: str
    guard_crate: str
    guard_kind: str          # "integration" or "unit"
    test_src_rel: str | None # e.g. "tests/local_unlock_owner_key.rs" or "tests/gate/main.rs"
    test_filter: str         # exact test path passed with --exact
    break_kind: str          # "replace", "delete_line", "delete_arm"
    rel_file: str            # relative to crate folder
    fn_spec: str | None
    old_code: str
    new_code: str
    raw_line: str

    @property
    def break_id(self) -> str:
        safe = re.sub(r"[^A-Za-z0-9_]", "_", self.crate)
        return f"{safe}_g{self.index}"

    @property
    def short_label(self) -> str:
        return f"{self.crate} ({self.notes_rel}:{self.line_no}) [{self.loss}] {self.guarantee}"


@dataclass
class MatchResolution:
    ok: bool
    spans: list[tuple[int, int]] = field(default_factory=list)
    is_const_fn: bool = False
    reason: str = ""


@dataclass
class CompiledTestBinary:
    package: str
    target_name: str
    target_kind: str        # "lib", "bin", "test", "bench", "example"
    src_rel: str            # path relative to package dir (POSIX slashes)
    executable: str
    cwd: str
    env: dict[str, str]

    @cached_property
    def test_names(self) -> set[str]:
        proc = subprocess.run(
            [self.executable, "--list", "--format", "terse"],
            cwd=self.cwd,
            env=self.env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            errors="replace",
        )
        if proc.returncode:
            raise RuntimeError(f"could not list tests in {self.executable}")
        return {
            line.removesuffix(": test")
            for line in proc.stdout.splitlines()
            if line.endswith(": test")
        }


# `(package, kind, source, target, exact name)` a resolved guard actually runs as.
GuardIdentity = tuple[str, str, str, str, str]


def guard_identity(binary: CompiledTestBinary, exact_test: str) -> GuardIdentity:
    return (binary.package, binary.target_kind, binary.src_rel, binary.target_name, exact_test)


def identity_drift(plain: GuardIdentity, broken: GuardIdentity) -> str:
    """Describe how the broken build's guard differs from the plain one (`""` if identical)."""
    fields = ("package", "kind", "source", "target", "name")
    return ", ".join(f"{f} `{a}` -> `{b}`" for f, a, b in zip(fields, plain, broken) if a != b)


@dataclass
class GuardRunResult:
    entry: GuardEntry
    mode: str               # "combined" or "isolated"
    passed: bool
    reason: str = ""
    plain_ok: bool = False
    break_reds: int = 0
    repeats: int = 1


# ---------------------------------------------------------------------------
# Pure-Python Rust lexical scanner & masking
# ---------------------------------------------------------------------------

def _scan_quoted(text: str, start: int) -> int:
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
    n = len(text)
    if quote + 1 < n and text[quote + 1] == "\\":
        close = text.find("'", quote + 2)
        if close != -1 and close - quote <= 14 and "\n" not in text[quote:close]:
            # Handle '\'' where quote + 2 is '\''
            if text[quote + 2] == "'":
                close = text.find("'", quote + 3)
                if close != -1 and close - quote <= 14 and "\n" not in text[quote:close]:
                    return close + 1
                return None
            return close + 1
        return None
    if quote + 2 < n and text[quote + 2] == "'" and text[quote + 1] not in ("\n", "'"):
        return quote + 3
    return None


def _mask_rust_impl(text: str, keep_strings: bool, keep_chars: bool) -> str:
    """Blank comments (and optionally strings/chars) with spaces, keeping length and newlines."""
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
                end = text.find("\n", i + 2)
                if end == -1:
                    end = n
                blank(i, end)
                i = end
                continue
            if nxt == "*":
                depth = 1
                j = i + 2
                while j < n and depth > 0:
                    if text[j] == "/" and j + 1 < n and text[j + 1] == "*":
                        depth += 1
                        j += 2
                    elif text[j] == "*" and j + 1 < n and text[j + 1] == "/":
                        depth -= 1
                        j += 2
                    else:
                        j += 1
                blank(i, j)
                i = j
                continue

        if ch in ("r", "b", "c") and (i == 0 or text[i - 1] not in IDENTIFIER_CHARS):
            rm = RAW_STRING_START.match(text, i)
            if rm:
                hashes = rm.group(1)
                close_seq = '"' + hashes
                end_pos = text.find(close_seq, rm.end())
                end = n if end_pos == -1 else end_pos + len(close_seq)
                if not keep_strings:
                    blank(rm.end(), end - len(close_seq) if end_pos != -1 else end)
                i = end
                continue
            if ch in ("b", "c") and i + 1 < n and text[i + 1] == '"':
                end = _scan_quoted(text, i + 2)
                if not keep_strings:
                    blank(i + 2, end - 1 if end > i + 2 and text[end - 1] == '"' else end)
                i = end
                continue
            if ch == "b" and i + 1 < n and text[i + 1] == "'":
                end = _scan_char_literal(text, i + 1)
                if end is not None:
                    if not keep_chars:
                        blank(i + 2, end - 1)
                    i = end
                    continue

        if ch == '"':
            end = _scan_quoted(text, i + 1)
            if not keep_strings:
                blank(i + 1, end - 1 if end > i + 1 and text[end - 1] == '"' else end)
            i = end
            continue

        if ch == "'":
            end = _scan_char_literal(text, i)
            if end is not None:
                if not keep_chars:
                    blank(i + 1, end - 1)
                i = end
                continue

        i += 1

    return "".join(out)


def mask_rust(text: str) -> str:
    """Mask comments, string interiors, and char interiors with spaces."""
    return _mask_rust_impl(text, keep_strings=False, keep_chars=False)


def mask_comments_only(text: str) -> str:
    """Mask comments with spaces while keeping string and char literals intact."""
    return _mask_rust_impl(text, keep_strings=True, keep_chars=True)


def matching_close(masked: str, open_idx: int) -> int:
    """Index of the delimiter matching `masked[open_idx]` ({, (, [), or len(masked)-1."""
    open_ch = masked[open_idx]
    close_ch = {"{": "}", "(": ")", "[": "]"}[open_ch]
    depth = 0
    for i in range(open_idx, len(masked)):
        ch = masked[i]
        if ch == open_ch:
            depth += 1
        elif ch == close_ch:
            depth -= 1
            if depth == 0:
                return i
    return len(masked) - 1


def balanced_delimiters(code: str) -> bool:
    """True iff (), [], {} are balanced in `mask_rust(code)`."""
    masked = mask_rust(code)
    stack: list[str] = []
    pairs = {")": "(", "]": "[", "}": "{"}
    for ch in masked:
        if ch in "([{":
            stack.append(ch)
        elif ch in ")]}":
            if not stack or stack[-1] != pairs[ch]:
                return False
            stack.pop()
    return not stack


def find_top_level(masked: str, needle: str, start: int = 0, end: int | None = None) -> int:
    """Find `needle` at (), [], {} depth 0 in `masked[start:end]`, or -1."""
    if end is None:
        end = len(masked)
    dp = db = dc = 0
    nlen = len(needle)
    i = start
    while i < end:
        if dp == 0 and db == 0 and dc == 0 and masked.startswith(needle, i):
            return i
        ch = masked[i]
        if ch == "(":
            dp += 1
        elif ch == ")":
            dp -= 1
        elif ch == "[":
            db += 1
        elif ch == "]":
            db -= 1
        elif ch == "{":
            dc += 1
        elif ch == "}":
            dc -= 1
        i += 1
    return -1


def split_top_level(text: str, masked: str, sep: str) -> list[str]:
    """Split `text` on `sep` at (), [], {} depth 0."""
    parts: list[str] = []
    dp = db = dc = 0
    start = 0
    i = 0
    n = len(text)
    slen = len(sep)
    while i < n:
        if dp == 0 and db == 0 and dc == 0 and masked.startswith(sep, i):
            parts.append(text[start:i])
            i += slen
            start = i
            continue
        ch = masked[i]
        if ch == "(":
            dp += 1
        elif ch == ")":
            dp -= 1
        elif ch == "[":
            db += 1
        elif ch == "]":
            db -= 1
        elif ch == "{":
            dc += 1
        elif ch == "}":
            dc -= 1
        i += 1
    parts.append(text[start:])
    return parts


# ---------------------------------------------------------------------------
# Workspace & NOTES.md loading (no Cargo)
# ---------------------------------------------------------------------------

def load_workspace(workspace_root: Path) -> tuple[dict[str, MemberInfo], dict[str, str], str | None]:
    """Read workspace members and feature unifier directly from Cargo.toml manifests."""
    root_manifest = workspace_root / "Cargo.toml"
    if not root_manifest.is_file():
        raise ValueError(f"not a Cargo workspace (missing {root_manifest})")
    with root_manifest.open("rb") as f:
        root_toml = tomllib.load(f)
    ws = root_toml.get("workspace") or {}
    member_globs = ws.get("members") or []
    exclude_set: set[str] = set()
    for pat in ws.get("exclude") or []:
        for p in glob.glob(str(workspace_root / pat)):
            exclude_set.add(os.path.realpath(p))

    members: dict[str, MemberInfo] = {}
    by_rel_dir: dict[str, str] = {}

    def register(crate_dir: Path) -> None:
        if os.path.realpath(crate_dir) in exclude_set:
            return
        manifest = crate_dir / "Cargo.toml"
        if not manifest.is_file():
            return
        with manifest.open("rb") as f:
            ct = tomllib.load(f)
        pkg = ct.get("package")
        if not pkg or "name" not in pkg:
            return
        name = pkg["name"]
        version = pkg.get("version", "0.0.0")
        if isinstance(version, dict):
            version = (ws.get("package") or {}).get("version", "0.0.0")
        rel = os.path.relpath(crate_dir, workspace_root).replace(os.sep, "/")
        members[name] = MemberInfo(
            name=name,
            rel_dir=rel,
            abs_dir=crate_dir.resolve(),
            manifest=manifest.resolve(),
            version=str(version),
            cargo_toml=ct,
        )
        by_rel_dir[rel] = name

    if member_globs:
        for pat in member_globs:
            for match in sorted(glob.glob(str(workspace_root / pat))):
                p = Path(match)
                if p.is_dir():
                    register(p)
    else:
        register(workspace_root)

    unifier = ((ws.get("metadata") or {}).get("tests") or {}).get("unify_features_with")
    if unifier and unifier not in members:
        unifier = None
    if unifier is None and "workspace-hack" in members:
        unifier = "workspace-hack"
    return members, by_rel_dir, unifier


def parse_guard_spec(crate: str, guard: str, other_crate: str | None) -> tuple[str, str, str | None, str]:
    guard_crate = other_crate or crate
    if ".rs::" in guard:
        prefix, test_name = guard.split(".rs::", 1)
        return guard_crate, "integration", prefix + ".rs", test_name
    return guard_crate, "unit", None, guard


def parse_notes_guards(member: MemberInfo) -> tuple[list[GuardEntry], list[str]]:
    """Parse `## Five-Loss Guard List` bullets from `<crate>/NOTES.md`.

    Returns `(entries, parse_errors)`.
    """
    notes = member.abs_dir / "NOTES.md"
    if not notes.is_file():
        return [], []
    text = notes.read_text(encoding="utf-8")
    sm = SECTION_RE.search(text)
    if not sm:
        return [], []
    notes_rel = f"{member.rel_dir}/NOTES.md" if member.rel_dir != "." else "NOTES.md"
    sec_start = sm.end()
    rest = text[sec_start:]
    nm = NEXT_SECTION_RE.search(rest)
    sec = rest[: nm.start()] if nm else rest
    base_line = text[:sec_start].count("\n") + 1

    entries: list[GuardEntry] = []
    errors: list[str] = []
    idx = 0
    for offset, raw in enumerate(sec.splitlines()):
        line_no = base_line + offset
        stripped = raw.strip()
        if not stripped.startswith("- "):
            continue
        if not stripped.startswith("- **"):
            continue
        bm = BULLET_RE.match(stripped)
        if not bm:
            errors.append(f"{notes_rel}:{line_no}: malformed guard bullet: {stripped[:120]}")
            continue
        loss, guarantee, guard, other_crate, brk = bm.groups()
        m_rep = BREAK_REPLACE_RE.match(brk.strip())
        m_del = BREAK_DELETE_RE.match(brk.strip()) if not m_rep else None
        if m_rep:
            rel_file, fn_spec, old_code, new_code = m_rep.groups()
            break_kind = "replace"
        elif m_del:
            rel_file, fn_spec, del_kind, old_code = m_del.groups()
            new_code = ""
            break_kind = f"delete_{del_kind}"
        else:
            errors.append(f"{notes_rel}:{line_no}: unparsed Break clause: {brk[:120]}")
            continue
        idx += 1
        guard_crate, guard_kind, test_src_rel, test_filter = parse_guard_spec(
            member.name, guard, other_crate
        )
        entries.append(
            GuardEntry(
                crate=member.name,
                notes_rel=notes_rel,
                line_no=line_no,
                index=idx,
                loss=loss.strip(),
                guarantee=guarantee.strip(),
                guard=guard.strip(),
                guard_crate=guard_crate,
                guard_kind=guard_kind,
                test_src_rel=test_src_rel,
                test_filter=test_filter,
                break_kind=break_kind,
                rel_file=rel_file.strip(),
                fn_spec=fn_spec.strip() if fn_spec else None,
                old_code=old_code,
                new_code=new_code,
                raw_line=stripped,
            )
        )
    return entries, errors


# ---------------------------------------------------------------------------
# Break resolution against source files
# ---------------------------------------------------------------------------

def ws_fold_regex(snippet: str) -> re.Pattern[str]:
    parts = re.split(r"\s+", snippet.strip())
    return re.compile(r"\s+".join(re.escape(p) for p in parts))


def _header_is_const_fn(masked: str, fn_kw_pos: int) -> bool:
    """True if the modifiers immediately preceding `fn` include `const`."""
    i = fn_kw_pos - 1
    while i >= 0 and masked[i] not in ";{}":
        i -= 1
    header = masked[i + 1 : fn_kw_pos]
    return re.search(r"\bconst\b", header) is not None


def find_fn_spans(src: str, masked: str, fn_spec: str) -> list[tuple[int, int, int, bool]]:
    """Find `(fn_start, body_open, body_close_excl, is_const_fn)` for `fn_spec`."""
    parts = fn_spec.split("::")
    fn_name = parts[-1]
    qualifier = parts[-2] if len(parts) >= 2 else None
    pat = re.compile(r"\bfn\s+" + re.escape(fn_name) + r"\b")
    spans: list[tuple[int, int, int, bool]] = []
    n = len(masked)
    for m in pat.finditer(masked):
        i = m.end()
        dp = db = da = 0
        body_open: int | None = None
        while i < n:
            ch = masked[i]
            if ch == "(":
                dp += 1
            elif ch == ")":
                dp -= 1
            elif ch == "[":
                db += 1
            elif ch == "]":
                db -= 1
            elif ch == "<" and dp == 0 and db == 0:
                if not (i > 0 and masked[i - 1] == "-"):
                    da += 1
            elif ch == ">" and dp == 0 and db == 0:
                if i > 0 and masked[i - 1] in ("-", "="):
                    pass
                elif da > 0:
                    da -= 1
            elif ch == "{" and dp == 0 and db == 0 and da == 0:
                body_open = i
                break
            elif ch == ";" and dp == 0 and db == 0 and da == 0:
                break
            i += 1
        if body_open is None:
            continue
        body_close = matching_close(masked, body_open)
        spans.append((m.start(), body_open, body_close + 1, _header_is_const_fn(masked, m.start())))

    if qualifier and len(spans) > 1:
        block_pat = re.compile(
            r"\b(?:impl|mod|trait)\b[^{;]*\b" + re.escape(qualifier) + r"\b[^{;]*\{"
        )
        enclosing: list[tuple[int, int]] = []
        for bm in block_pat.finditer(masked):
            ob = bm.end() - 1
            cb = matching_close(masked, ob)
            enclosing.append((ob, cb + 1))
        filtered = [sp for sp in spans if any(a <= sp[0] and sp[2] <= b for a, b in enclosing)]
        if filtered:
            spans = filtered
    return spans


def resolve_break(crate_dir: Path, entry: GuardEntry) -> MatchResolution:
    """Locate the exact source span(s) where `entry`'s break applies."""
    fpath = crate_dir / entry.rel_file
    if not fpath.is_file():
        return MatchResolution(ok=False, reason=f"file not found: {entry.rel_file}")
    src = fpath.read_text(encoding="utf-8")
    no_comments = mask_comments_only(src)
    rx = ws_fold_regex(entry.old_code)

    if entry.fn_spec:
        masked = mask_rust(src)
        fn_spans = find_fn_spans(src, masked, entry.fn_spec)
        if not fn_spans:
            return MatchResolution(
                ok=False,
                reason=f"function `{entry.fn_spec}` not found in {entry.rel_file}",
            )
        matching_fns: list[tuple[list[tuple[int, int]], bool]] = []
        for _fn_start, body_open, body_end, is_const in fn_spans:
            hits = [(m.start(), m.end()) for m in rx.finditer(no_comments, body_open, body_end)]
            if hits:
                matching_fns.append((hits, is_const))
        if not matching_fns:
            return MatchResolution(
                ok=False,
                reason=f"break snippet not found in `{entry.fn_spec}` of {entry.rel_file}",
            )
        if len(matching_fns) > 1:
            return MatchResolution(
                ok=False,
                reason=(
                    f"break snippet matched in {len(matching_fns)} distinct `{entry.fn_spec}` "
                    f"functions in {entry.rel_file}"
                ),
            )
        hits, is_const = matching_fns[0]
        return MatchResolution(ok=True, spans=hits, is_const_fn=is_const)

    hits = [(m.start(), m.end()) for m in rx.finditer(no_comments)]
    if not hits:
        return MatchResolution(ok=False, reason=f"break snippet not found in {entry.rel_file}")
    if len(hits) > 1:
        return MatchResolution(
            ok=False,
            reason=(
                f"break snippet matched {len(hits)} times in {entry.rel_file} "
                f"without a function scope"
            ),
        )
    return MatchResolution(ok=True, spans=hits, is_const_fn=False)


# ---------------------------------------------------------------------------
# Combined one-build Rust switcher (pure Python)
# ---------------------------------------------------------------------------

def _switch_cond(break_id: str) -> str:
    return f'std::env::var("{ENV_SWITCH}").as_deref() == Ok("{break_id}")'


def _normalize_ws(s: str) -> str:
    return " ".join(s.split())


def _is_bare_closure(code: str) -> bool:
    s = code.strip()
    if s.startswith("move "):
        s = s[5:].lstrip()
    return s.startswith("|")


def _extract_idents(s: str) -> list[str]:
    return re.findall(r"\b[A-Za-z_][A-Za-z0-9_]*\b", mask_rust(s))


def _patterns_compatible_for_keeping_old(old_pat: str, new_pat: str, new_rhs: str) -> bool:
    """True if `new_pat` equals `old_pat` or only renames bindings to `_` / `_name` unused in `new_rhs`."""
    if _normalize_ws(old_pat) == _normalize_ws(new_pat):
        return True
    old_toks = re.findall(r"[A-Za-z_][A-Za-z0-9_]*|[^\sA-Za-z0-9_]", old_pat)
    new_toks = re.findall(r"[A-Za-z_][A-Za-z0-9_]*|[^\sA-Za-z0-9_]", new_pat)
    if len(old_toks) != len(new_toks):
        return False
    renamed_unused: list[str] = []
    for o, n in zip(old_toks, new_toks):
        if o == n:
            continue
        if n == "_" or n == f"_{o}":
            if n != "_":
                renamed_unused.append(n)
            continue
        return False
    rhs_idents = set(_extract_idents(new_rhs))
    return all(r not in rhs_idents for r in renamed_unused)


def _has_top_level_let(code: str) -> bool:
    masked = mask_rust(code)
    dp = db = dc = 0
    i = 0
    n = len(masked)
    while i < n:
        ch = masked[i]
        if dp == 0 and db == 0 and dc == 0:
            if masked.startswith("let", i) and (i == 0 or masked[i - 1] not in IDENTIFIER_CHARS):
                after = i + 3
                if after < n and masked[after] not in IDENTIFIER_CHARS:
                    return True
        if ch == "(":
            dp += 1
        elif ch == ")":
            dp -= 1
        elif ch == "[":
            db += 1
        elif ch == "]":
            db -= 1
        elif ch == "{":
            dc += 1
        elif ch == "}":
            dc -= 1
        i += 1
    return False


def _split_closure_snippet(text: str) -> tuple[str, str, str, str, str] | None:
    """Split a snippet containing a closure into `(prefix, move_kw, params, body, suffix)`.

    Recognizes:
      1) `let [mut] var[: T] = [move ]|params| body;`
      2) `<prefix>([move ]|params| body)<suffix>`
    """
    masked = mask_rust(text)

    # Form 1: let binding directly to a closure
    m_let = re.match(r"^(let\s+(?:mut\s+)?[A-Za-z_][A-Za-z0-9_]*\s*(?::[^=]+)?=\s*)(move\s+)?\|", text, re.DOTALL)
    if m_let:
        pstart = m_let.end() - 1
        pend = masked.find("|", pstart + 1)
        if pend != -1:
            body_and_semi = text[pend + 1 :]
            if body_and_semi.rstrip().endswith(";"):
                body = body_and_semi.rstrip()[:-1].strip()
                if balanced_delimiters(body):
                    return m_let.group(1), (m_let.group(2) or ""), text[pstart + 1 : pend], body, ";"

    # Form 2: call argument closure `...([move ]|params| body)...`
    n = len(masked)
    i = 0
    while i < n:
        if masked[i] == "(":
            j = i + 1
            while j < n and masked[j].isspace():
                j += 1
            move_kw = ""
            if masked.startswith("move", j) and j + 4 < n and masked[j + 4].isspace():
                move_kw = text[j : j + 4] + " "
                j += 4
                while j < n and masked[j].isspace():
                    j += 1
            if j < n and masked[j] == "|":
                close_paren = matching_close(masked, i)
                if close_paren > j and masked[close_paren] == ")":
                    pend = masked.find("|", j + 1, close_paren)
                    if pend != -1:
                        params = text[j + 1 : pend]
                        body = text[pend + 1 : close_paren].strip()
                        if body and balanced_delimiters(body):
                            return text[: i + 1], move_kw, params, body, text[close_paren:]
        i += 1
    return None


def _parse_let_stmt(stmt: str) -> tuple[str, str, str, str] | None:
    """Parse `let [mut ]<ident>[: <ty>] = <expr>` (without trailing `;`)."""
    s = stmt.strip()
    if not s.startswith("let ") and not s.startswith("let\t") and not s.startswith("let\n"):
        return None
    masked = mask_rust(s)
    eq = find_top_level(masked, "=")
    if eq == -1:
        return None
    if eq + 1 < len(masked) and masked[eq + 1] == "=":
        return None
    if eq > 0 and masked[eq - 1] in ("!", "<", ">"):
        return None
    lhs = s[3:eq].strip()
    rhs = s[eq + 1 :].strip()
    if not rhs or not balanced_delimiters(rhs):
        return None
    m = re.match(r"^(mut\s+)?([A-Za-z_][A-Za-z0-9_]*)(\s*:\s*.+)?$", lhs, re.DOTALL)
    if not m:
        return None
    return (m.group(1) or ""), m.group(2), (m.group(3) or ""), rhs


def _is_unsafe_let_stmt(stmt: str, parsed: tuple[str, str, str, str] | None) -> bool:
    """True if `stmt` is a `let` statement other than plain discard `let _[: Ty] = <expr>`."""
    cleaned = mask_rust(stmt).lstrip()
    while True:
        m_attr = re.match(r"^#\s*\[", cleaned)
        if not m_attr:
            break
        open_idx = m_attr.end() - 1
        close = matching_close(cleaned, open_idx)
        if close <= open_idx or cleaned[close] != "]":
            return True
        cleaned = cleaned[close + 1 :].lstrip()
    if not re.match(r"^let\b", cleaned):
        return False
    return not (parsed is not None and parsed[0] == "" and parsed[1] == "_")


def _split_match_guard(lhs: str) -> tuple[str, str | None]:
    """Split match arm LHS `<pat> [if <guard>]` at top-level `if`."""
    masked = mask_rust(lhs)
    dp = db = dc = 0
    i = 0
    n = len(masked)
    while i < n:
        if dp == 0 and db == 0 and dc == 0:
            if (
                masked.startswith("if", i)
                and (i == 0 or masked[i - 1] not in IDENTIFIER_CHARS)
                and (i + 2 == n or masked[i + 2] not in IDENTIFIER_CHARS)
            ):
                return lhs[:i].strip(), lhs[i + 2 :].strip()
        ch = masked[i]
        if ch == "(":
            dp += 1
        elif ch == ")":
            dp -= 1
        elif ch == "[":
            db += 1
        elif ch == "]":
            db -= 1
        elif ch == "{":
            dc += 1
        elif ch == "}":
            dc -= 1
        i += 1
    return lhs.strip(), None


def rewrite_for_combined_switch(
    old_src: str, new_code: str, break_kind: str, break_id: str
) -> str | None:
    """Return switched Rust replacement for `(old_src, new_code)` or `None` to fall back."""
    sw = _switch_cond(break_id)
    old_n = old_src.strip()
    new_n = new_code.strip()

    # Case A: match arm deletion -> always isolated fallback
    if break_kind == "delete_arm":
        return None

    # Case B: line deletion
    if break_kind == "delete_line":
        if old_n.startswith("|| ") and balanced_delimiters(old_n[3:]):
            return f"|| (!({sw}) && ({old_n[3:]}))"
        if old_n.startswith("&& ") and balanced_delimiters(old_n[3:]):
            return f"&& (({sw}) || ({old_n[3:]}))"
        if (
            old_n.startswith(".")
            or old_n.startswith("|")
            or re.match(r"^let\b", old_n)
        ):
            return None
        if (
            old_n.endswith(";") or (old_n.startswith("if ") and old_n.endswith("}"))
        ) and balanced_delimiters(old_n):
            return f"if !({sw}) {{ {old_n} }}"
        return None

    if break_kind != "replace" or not old_n or not new_n:
        return None

    # Rule C1: `if let <pat> = <expr> {`
    m_old_il = re.match(r"^(\}?\s*else\s+)?if\s+let\s+(.+?)\s*\{$", old_n, re.DOTALL)
    m_new_il = re.match(r"^(\}?\s*else\s+)?if\s+let\s+(.+?)\s*\{$", new_n, re.DOTALL)
    if m_old_il and m_new_il:
        p_old = m_old_il.group(1) or ""
        p_new = m_new_il.group(1) or ""
        if _normalize_ws(p_old) == _normalize_ws(p_new):
            o_rest = m_old_il.group(2)
            n_rest = m_new_il.group(2)
            o_eq = find_top_level(mask_rust(o_rest), "=")
            n_eq = find_top_level(mask_rust(n_rest), "=")
            if o_eq > 0 and n_eq > 0:
                o_pat, o_expr = o_rest[:o_eq].strip(), o_rest[o_eq + 1 :].strip()
                n_pat, n_expr = n_rest[:n_eq].strip(), n_rest[n_eq + 1 :].strip()
                if (
                    _normalize_ws(o_pat) == _normalize_ws(n_pat)
                    and balanced_delimiters(o_expr)
                    and balanced_delimiters(n_expr)
                    and not _has_top_level_let(o_expr)
                    and not _has_top_level_let(n_expr)
                    and find_top_level(mask_rust(o_expr), "&&") == -1
                ):
                    return f"{p_old}if let {o_pat} = (if {sw} {{ ({n_expr}) }} else {{ ({o_expr}) }}) {{"

    # Rule C2: `if <cond> {` / `} else if <cond> {` / `if <cond>`
    m_old_if = re.match(r"^(\}?\s*else\s+)?if\s+(.+?)(\s*\{)?$", old_n, re.DOTALL)
    m_new_if = re.match(r"^(\}?\s*else\s+)?if\s+(.+?)(\s*\{)?$", new_n, re.DOTALL)
    if m_old_if and m_new_if:
        p_old, o_cond, b_old = m_old_if.group(1) or "", m_old_if.group(2).strip(), m_old_if.group(3) or ""
        p_new, n_cond, b_new = m_new_if.group(1) or "", m_new_if.group(2).strip(), m_new_if.group(3) or ""
        if (
            _normalize_ws(p_old) == _normalize_ws(p_new)
            and bool(b_old) == bool(b_new)
            and not o_cond.startswith("let ")
            and not n_cond.startswith("let ")
            and not _has_top_level_let(o_cond)
            and not _has_top_level_let(n_cond)
            and balanced_delimiters(o_cond)
            and balanced_delimiters(n_cond)
        ):
            inner = f"if {sw} {{ ({n_cond}) }} else {{ ({o_cond}) }}"
            if b_old:
                return f"{p_old}if {inner}{b_old}"
            return f"{p_old}if ({inner})"

    # Rule C3 & C4: Match arm (`<pat> [if <guard>] => <rhs>`)
    o_arrow = find_top_level(mask_rust(old_n), "=>")
    n_arrow = find_top_level(mask_rust(new_n), "=>")
    if o_arrow != -1 and n_arrow != -1:
        o_lhs, o_rhs = old_n[:o_arrow].strip(), old_n[o_arrow + 2 :].strip()
        n_lhs, n_rhs = new_n[:n_arrow].strip(), new_n[n_arrow + 2 :].strip()
        # Rule C3: Match arm guard change with identical RHS
        if _normalize_ws(o_rhs) == _normalize_ws(n_rhs):
            o_pat, o_guard = _split_match_guard(o_lhs)
            n_pat, n_guard = _split_match_guard(n_lhs)
            if o_guard is not None or n_guard is not None:
                o_g = o_guard if o_guard is not None else "true"
                n_g = n_guard if n_guard is not None else "true"
                if (
                    _patterns_compatible_for_keeping_old(o_pat, n_pat, n_g)
                    and balanced_delimiters(o_g)
                    and balanced_delimiters(n_g)
                    and not _has_top_level_let(o_g)
                    and not _has_top_level_let(n_g)
                ):
                    return f"{o_pat} if if {sw} {{ ({n_g}) }} else {{ ({o_g}) }} => {o_rhs}"
        # Rule C4: Match arm RHS change with compatible LHS pattern
        o_has_comma = o_rhs.endswith(",")
        n_has_comma = n_rhs.endswith(",")
        o_body = o_rhs[:-1].strip() if o_has_comma else o_rhs
        n_body = n_rhs[:-1].strip() if n_has_comma else n_rhs
        if (
            o_has_comma == n_has_comma
            and o_body
            and n_body
            and balanced_delimiters(o_body)
            and balanced_delimiters(n_body)
            and not _is_bare_closure(o_body)
            and not _is_bare_closure(n_body)
            and _patterns_compatible_for_keeping_old(o_lhs, n_lhs, n_body)
        ):
            comma = "," if o_has_comma else ""
            return f"{o_lhs} => {{ if {sw} {{ ({n_body}) }} else {{ ({o_body}) }} }}{comma}"
        return None

    # Rule C5: Closure body switch (keeps a single concrete closure type)
    c_old = _split_closure_snippet(old_n)
    c_new = _split_closure_snippet(new_n)
    if c_old and c_new:
        op, om, oparams, obody, osuf = c_old
        np, nm, nparams, nbody, nsuf = c_new
        if (
            _normalize_ws(op) == _normalize_ws(np)
            and _normalize_ws(om) == _normalize_ws(nm)
            and _normalize_ws(osuf) == _normalize_ws(nsuf)
            and _patterns_compatible_for_keeping_old(oparams, nparams, nbody)
        ):
            return f"{op}{om}|{oparams}| {{ if {sw} {{ ({nbody}) }} else {{ ({obody}) }} }}{osuf}"

    # Rule C6: `let` binding statement(s)
    if old_n.endswith(";") and new_n.endswith(";") and balanced_delimiters(old_n) and balanced_delimiters(new_n):
        o_stmts = [x.strip() for x in split_top_level(old_n, mask_rust(old_n), ";") if x.strip()]
        n_stmts = [x.strip() for x in split_top_level(new_n, mask_rust(new_n), ";") if x.strip()]
        o_lets = [_parse_let_stmt(s) for s in o_stmts]
        n_lets = [_parse_let_stmt(s) for s in n_stmts]
        if o_lets and n_lets and all(o_lets) and all(n_lets):
            o_typed = [x for x in o_lets if x is not None]
            n_typed = [x for x in n_lets if x is not None]
            o_names = [x[1] for x in o_typed]
            n_names = [x[1] for x in n_typed]
            if o_names == n_names and all(v != "_" for v in o_names):
                if len(o_typed) == 1:
                    o_mut, var, o_ty, o_rhs = o_typed[0]
                    n_mut, _, n_ty, n_rhs = n_typed[0]
                    if o_mut == n_mut and not _is_bare_closure(o_rhs) and not _is_bare_closure(n_rhs):
                        ty = n_ty or o_ty
                        return f"let {o_mut}{var}{ty} = if {sw} {{ ({n_rhs}) }} else {{ ({o_rhs}) }};"
                else:
                    if all(x[0] == "" for x in o_typed) and all(x[0] == "" for x in n_typed):
                        tup = ", ".join(o_names)
                        return f"let ({tup}) = if {sw} {{ {new_n} ({tup}) }} else {{ {old_n} ({tup}) }};"

        # Rule C7: Standalone statement(s) ending with `;` (no escaping or destructuring `let`)
        o_binds = any(_is_unsafe_let_stmt(s, p) for s, p in zip(o_stmts, o_lets))
        n_binds = any(_is_unsafe_let_stmt(s, p) for s, p in zip(n_stmts, n_lets))
        if not o_binds and not n_binds and not old_n.startswith(".") and not new_n.startswith("."):
            return f"if {sw} {{ {new_n} }} else {{ {old_n} }}"
        return None

    # Rule C8: Boolean tail (`|| <expr>` or `&& <expr>`)
    for op in ("|| ", "&& "):
        if old_n.startswith(op) and new_n.startswith(op):
            o_rest = old_n[len(op) :].strip()
            n_rest = new_n[len(op) :].strip()
            if (
                balanced_delimiters(o_rest)
                and balanced_delimiters(n_rest)
                and not _has_top_level_let(o_rest)
                and not _has_top_level_let(n_rest)
            ):
                return f"{op}(if {sw} {{ ({n_rest}) }} else {{ ({o_rest}) }})"

    # Rule C9: Shared leading `(` prefix on a multi-line expression
    if old_n.startswith("(") and new_n.startswith("("):
        o_rest = old_n[1:].strip()
        n_rest = new_n[1:].strip()
        if (
            not balanced_delimiters(old_n)
            and balanced_delimiters(o_rest)
            and balanced_delimiters(n_rest)
            and not _has_top_level_let(o_rest)
            and not _has_top_level_let(n_rest)
        ):
            return f"((if {sw} {{ ({n_rest}) }} else {{ ({o_rest}) }})"

    # Rule C10: Comma-terminated expression (e.g. function/macro arg)
    if old_n.endswith(",") and new_n.endswith(","):
        o_expr = old_n[:-1].strip()
        n_expr = new_n[:-1].strip()
        if (
            o_expr
            and n_expr
            and balanced_delimiters(o_expr)
            and balanced_delimiters(n_expr)
            and not _is_bare_closure(o_expr)
            and not _is_bare_closure(n_expr)
            and find_top_level(mask_rust(o_expr), ";") == -1
            and find_top_level(mask_rust(o_expr), ",") == -1
            and find_top_level(mask_rust(o_expr), "=>") == -1
            and not o_expr.startswith(".")
            and not n_expr.startswith(".")
        ):
            # Handle `field: expr,` cleanly
            m_of = re.match(r"^([A-Za-z_][A-Za-z0-9_]*\s*:\s*)(.+)$", o_expr, re.DOTALL)
            m_nf = re.match(r"^([A-Za-z_][A-Za-z0-9_]*\s*:\s*)(.+)$", n_expr, re.DOTALL)
            if m_of and m_nf and _normalize_ws(m_of.group(1)) == _normalize_ws(m_nf.group(1)):
                return f"{m_of.group(1)}(if {sw} {{ ({m_nf.group(2).strip()}) }} else {{ ({m_of.group(2).strip()}) }}),"
            if find_top_level(mask_rust(o_expr), ":") == -1 or "::" in o_expr:
                return f"(if {sw} {{ ({n_expr}) }} else {{ ({o_expr}) }}),"

    # Rule C11: Plain expression
    disallowed_starts = (
        ".", "|", "}", "let ", "fn ", "pub ", "struct ", "enum ", "impl ",
        "use ", "type ", "const ", "static ", "mod ", "trait ", "where ", "else ",
    )
    if (
        not any(old_n.startswith(p) for p in disallowed_starts)
        and not any(new_n.startswith(p) for p in disallowed_starts)
        and not old_n.endswith((";", ",", "{"))
        and not new_n.endswith((";", ",", "{"))
        and not _is_bare_closure(old_n)
        and not _is_bare_closure(new_n)
        and balanced_delimiters(old_n)
        and balanced_delimiters(new_n)
        and not _has_top_level_let(old_n)
        and not _has_top_level_let(new_n)
        and find_top_level(mask_rust(old_n), ";") == -1
        and find_top_level(mask_rust(old_n), "=>") == -1
    ):
        return f"(if {sw} {{ ({new_n}) }} else {{ ({old_n}) }})"

    return None


def _crate_is_no_std(crate_dir: Path) -> bool:
    lib_rs = crate_dir / "src" / "lib.rs"
    if not lib_rs.is_file():
        return False
    return re.search(r"#!\s*\[\s*no_std\s*\]", mask_comments_only(lib_rs.read_text(encoding="utf-8"))) is not None


def _guard_test_clears_env(members: dict[str, MemberInfo], entry: GuardEntry) -> bool:
    """True when an integration test for a `src/bin/` break clears child env (`env_clear`)."""
    if entry.guard_kind != "integration" or not entry.test_src_rel:
        return False
    if not entry.rel_file.startswith("src/bin/"):
        return False
    guard_member = members.get(entry.guard_crate)
    if not guard_member:
        return False
    test_file = guard_member.abs_dir / entry.test_src_rel
    candidates = [test_file] if test_file.is_file() else []
    if not candidates:
        stem = Path(entry.test_src_rel).name
        tests_dir = guard_member.abs_dir / "tests"
        if tests_dir.is_dir():
            candidates = sorted(p for p in tests_dir.glob(f"*/{stem}") if p.is_file())
    return any(
        "env_clear" in mask_comments_only(cand.read_text(encoding="utf-8"))
        for cand in candidates
    )


# ---------------------------------------------------------------------------
# Throwaway copy & safe file editing with mtime management
# ---------------------------------------------------------------------------

def copy_workspace_to(src_root: Path, dst_root: Path) -> None:
    """Create a throwaway copy of `src_root` at `dst_root`, skipping `.git` and `target`."""
    dst_root.mkdir(parents=True, exist_ok=True)
    # Fresh timestamps invalidate the previous scratch tree's mutations even
    # when the original source predates the cached guard binaries.
    for child in sorted(src_root.iterdir()):
        if child.name in SKIP_COPY_DIRS:
            continue
        dst = dst_root / child.name
        if child.is_dir() and not child.is_symlink():
            if sys.platform.startswith("linux"):
                res = subprocess.run(
                    ["cp", "-a", "--no-preserve=timestamps", "--reflink=auto", str(child), str(dst)],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )
                if res.returncode == 0:
                    continue
                if dst.exists():
                    shutil.rmtree(dst)
            shutil.copytree(
                child,
                dst,
                symlinks=True,
                copy_function=shutil.copy,
                ignore=shutil.ignore_patterns(".git", "target", "node_modules"),
            )
        else:
            shutil.copy(child, dst, follow_symlinks=False)


def _min_stack_bytes() -> str:
    try:
        cur = int(os.environ.get("RUST_MIN_STACK", "0") or 0)
    except ValueError:
        cur = 0
    return str(max(cur, 16777216))


def _configure_fast_throwaway_profile(
    scratch_root: Path, scratch_members: dict[str, MemberInfo]
) -> None:
    """Keep registry dependencies warm in the guard profile while rebuilding path crates cheaply."""
    manifest = scratch_root / "Cargo.toml"
    if not manifest.is_file():
        return
    raw = manifest.read_text(encoding="utf-8")
    if "# check-guards-fast-profile" in raw:
        return
    with manifest.open("rb") as f:
        data = tomllib.load(f)
    profiles = data.get("profile") or {}
    dev_prof = profiles.get("dev") or {}
    dev_pkgs = dev_prof.get("package") or {}
    # Only tune when the workspace explicitly optimizes dev builds (`opt-level` > 0).
    if not dev_prof.get("opt-level"):
        return

    lines = ["\n# check-guards-fast-profile (throwaway copy only)"]
    for name, m in sorted(scratch_members.items()):
        if name in dev_pkgs:
            continue
        if (
            m.rel_dir.startswith(("hosts/", "proofs/", "packs/"))
            or name.startswith("core-gate")
        ):
            lines += [f'[profile.dev.package."{name}"]', "opt-level = 0", "debug = 0"]

    if len(lines) > 1:
        st = manifest.stat()
        manifest.unlink()
        manifest.write_text(raw + "\n".join(lines) + "\n", encoding="utf-8")
        now = time.time()
        os.utime(manifest, (now, max(now, st.st_mtime + 0.05)))


class ScratchEditor:
    """Tracks edited and pruned files inside a throwaway workspace copy and restores cleanly."""

    def __init__(self, root: Path) -> None:
        self.root = root.resolve()
        self._originals: dict[Path, tuple[bytes, int, int]] = {}
        self._pruned: dict[Path, Path] = {}
        self._prune_dir = self.root / ".pruned_tests"

    def write_text_mutated(self, path: Path, content: str) -> None:
        path = path.resolve()
        assert str(path).startswith(str(self.root) + os.sep), f"refusing write outside scratch: {path}"
        st = path.stat()
        if path not in self._originals:
            self._originals[path] = (path.read_bytes(), st.st_atime_ns, st.st_mtime_ns)
        prev_mtime = st.st_mtime
        path.unlink()
        path.write_text(content, encoding="utf-8")
        now = time.time()
        new_mtime = max(now, prev_mtime + 0.05)
        os.utime(path, (now, new_mtime))

    def restore_file(self, path: Path, preserve_mtime: bool = False) -> None:
        path = path.resolve()
        rec = self._originals.pop(path, None)
        if rec is None:
            return
        data, atime_ns, mtime_ns = rec
        prev_mtime = path.stat().st_mtime if path.exists() else 0.0
        if path.exists():
            path.unlink()
        path.write_bytes(data)
        if preserve_mtime:
            os.utime(path, ns=(atime_ns, mtime_ns))
        else:
            now = time.time()
            os.utime(path, (now, max(now, prev_mtime + 0.05)))

    def restore_all_edits(self, preserve_mtime: bool = False) -> None:
        for p in list(self._originals.keys()):
            self.restore_file(p, preserve_mtime=preserve_mtime)

    def set_pruned_tests(self, members: dict[str, MemberInfo], needed_by_crate: dict[str, set[str]]) -> None:
        """Keep only needed top-level `tests/*.rs` for crates in `needed_by_crate` (no [[test]])."""
        # Restore all previously pruned tests first so every crate's `tests/` tree
        # is complete before scanning transitive `mod`/`#[path]` helper dependencies.
        for orig, backup in list(self._pruned.items()):
            if backup.exists():
                shutil.move(str(backup), str(orig))
            del self._pruned[orig]

        for cname, needed in needed_by_crate.items():
            m = members.get(cname)
            if not m:
                continue
            ct = m.cargo_toml
            if ct.get("test") or ct.get("package", {}).get("autotests") is False:
                continue
            tests_dir = m.abs_dir / "tests"
            if not tests_dir.is_dir():
                continue
            top_files = sorted(
                p for p in tests_dir.iterdir()
                if p.is_file() and p.suffix == ".rs"
            )
            if not top_files:
                continue
            candidates = []
            for p in top_files:
                if p.name in ("mod.rs", "main.rs", "common.rs", "helpers.rs"):
                    continue
                rel = f"tests/{p.name}"
                if rel not in needed:
                    candidates.append(p)
            if not candidates:
                continue
            # Scan kept files under tests/ to a fixed point so we never hide a helper
            # file referenced directly or transitively by `mod` or `#[path]`.
            remaining = list(candidates)
            rem_set = set(remaining)
            to_scan: list[Path] = []
            for root_d, _dirs, files in os.walk(tests_dir):
                for fn in files:
                    if not fn.endswith(".rs"):
                        continue
                    fp = Path(root_d) / fn
                    if fp not in rem_set:
                        to_scan.append(fp)

            while to_scan and remaining:
                batch_texts: list[str] = []
                for fp in to_scan:
                    try:
                        batch_texts.append(fp.read_text(encoding="utf-8", errors="replace"))
                    except OSError:
                        pass
                joined_batch = "\n".join(batch_texts)
                newly_kept: list[Path] = []
                still_remaining: list[Path] = []
                for p in remaining:
                    stem = p.stem
                    if p.name in joined_batch or re.search(rf"\bmod\s+{re.escape(stem)}\b", joined_batch):
                        newly_kept.append(p)
                    else:
                        still_remaining.append(p)
                remaining = still_remaining
                to_scan = newly_kept

            if not remaining:
                continue
            self._prune_dir.mkdir(parents=True, exist_ok=True)
            crate_bak = self._prune_dir / cname
            crate_bak.mkdir(parents=True, exist_ok=True)
            for p in remaining:
                dst = crate_bak / p.name
                shutil.move(str(p), str(dst))
                self._pruned[p] = dst

    def restore_all_pruned(self) -> None:
        for orig, backup in list(self._pruned.items()):
            if backup.exists():
                shutil.move(str(backup), str(orig))
            del self._pruned[orig]
        if self._prune_dir.exists():
            shutil.rmtree(self._prune_dir, ignore_errors=True)

    def restore_everything(self, preserve_mtime: bool = False) -> None:
        self.restore_all_edits(preserve_mtime=preserve_mtime)
        self.restore_all_pruned()


# ---------------------------------------------------------------------------
# Cargo build (--no-run) and direct test binary execution
# ---------------------------------------------------------------------------

def resolve_target_dir(workspace_root: Path, explicit: str | None) -> Path:
    raw = explicit or os.environ.get("CHECK_GUARDS_TARGET") or os.environ.get("CARGO_TARGET_DIR")
    if raw:
        return Path(raw).resolve()
    return (workspace_root / "target").resolve()


def _toolchain_libdir(ws: Path) -> str:
    p = subprocess.run(["rustc", "--print", "target-libdir"], cwd=ws, capture_output=True, text=True)
    return p.stdout.strip() if p.returncode == 0 else ""


def _parse_stderr_error_locs(stderr: str) -> list[tuple[str, int]]:
    """Extract `(file_path, line_no)` from rustc error blocks (ignoring warnings)."""
    locs: list[tuple[str, int]] = []
    for block in re.split(r"\n\s*\n", stderr):
        head = block.lstrip()
        if not head.startswith("error"):
            continue
        for m in re.finditer(r"-->\s+([^:\n]+):(\d+):\d+", block):
            locs.append((m.group(1).strip().replace("\\", "/"), int(m.group(2))))
    return locs


def build_test_binaries(
    ws_root: Path,
    members: dict[str, MemberInfo],
    test_crates: list[str],
    unifier: str | None,
    target_dir: Path,
    verbose: bool = False,
) -> tuple[bool, list[CompiledTestBinary], list[tuple[str, int]], str]:
    """Run `cargo test --no-run` once and return built test binaries and any compile error locations."""
    pkgs = sorted(set(test_crates) | ({unifier} if unifier else set()))
    cmd = [*GUARD_CARGO, "--no-run", "--locked", "--message-format=json-render-diagnostics"]
    for pkg in pkgs:
        cmd += ["-p", pkg]

    env = dict(os.environ)
    env.pop(ENV_SWITCH, None)
    env["CARGO_TARGET_DIR"] = str(target_dir)
    env["CARGO_TERM_COLOR"] = "never"
    env["RUST_MIN_STACK"] = _min_stack_bytes()

    if verbose:
        print(f"  $ {' '.join(cmd)} (cwd={ws_root})", flush=True)

    proc = subprocess.run(
        cmd,
        cwd=ws_root,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        errors="replace",
    )

    by_manifest = {str(m.manifest): m for m in members.values()}
    test_crate_set = set(test_crates)
    libdir = _toolchain_libdir(ws_root)

    bin_exes_by_pkg: dict[str, dict[str, str]] = {}
    raw_test_artifacts: list[tuple[MemberInfo, dict, str]] = []
    error_locs: list[tuple[str, int]] = []

    for line in proc.stdout.splitlines():
        if not line.startswith("{"):
            continue
        try:
            msg = json.loads(line)
        except ValueError:
            continue
        reason = msg.get("reason")
        if reason == "compiler-message":
            m_obj = msg.get("message") or {}
            if m_obj.get("level") == "error":
                for sp in m_obj.get("spans") or []:
                    fn = sp.get("file_name")
                    ln = sp.get("line_start")
                    if fn and isinstance(ln, int):
                        error_locs.append((fn.replace("\\", "/"), ln))
        elif reason == "compiler-artifact":
            exe = msg.get("executable")
            if not exe:
                continue
            member = by_manifest.get(os.path.realpath(msg.get("manifest_path", "")))
            if not member:
                continue
            t = msg.get("target") or {}
            profile = msg.get("profile") or {}
            if profile.get("test") and member.name in test_crate_set:
                raw_test_artifacts.append((member, t, exe))
            elif not profile.get("test") and "bin" in (t.get("kind") or []):
                bin_exes_by_pkg.setdefault(member.name, {})[t["name"]] = exe

    binaries: list[CompiledTestBinary] = []
    for member, t, exe in raw_test_artifacts:
        kinds = t.get("kind") or ["lib"]
        kind = kinds[0] if kinds[0] in ("bin", "test", "bench", "example") else "lib"
        src_rel = os.path.relpath(t["src_path"], member.abs_dir).replace(os.sep, "/")
        version_parts = (member.version.split("-")[0].split("+")[0].split(".") + ["0", "0", "0"])[:3]
        run_env = dict(os.environ)
        run_env.pop(ENV_SWITCH, None)
        run_env[DYLIB_VAR] = os.pathsep.join(
            x for x in (os.path.dirname(exe), libdir, os.environ.get(DYLIB_VAR, "")) if x
        )
        run_env.update(
            {
                "CARGO_MANIFEST_DIR": str(member.abs_dir),
                "CARGO_MANIFEST_PATH": str(member.manifest),
                "CARGO_PKG_NAME": member.name,
                "CARGO_PKG_VERSION": member.version,
                "CARGO_PKG_VERSION_MAJOR": version_parts[0],
                "CARGO_PKG_VERSION_MINOR": version_parts[1],
                "CARGO_PKG_VERSION_PATCH": version_parts[2],
                "RUST_MIN_STACK": _min_stack_bytes(),
            }
        )
        for bname, bexe in bin_exes_by_pkg.get(member.name, {}).items():
            run_env[f"CARGO_BIN_EXE_{bname}"] = bexe
        binaries.append(
            CompiledTestBinary(
                package=member.name,
                target_name=t["name"],
                target_kind=kind,
                src_rel=src_rel,
                executable=exe,
                cwd=str(member.abs_dir),
                env=run_env,
            )
        )

    if proc.returncode != 0:
        for loc in _parse_stderr_error_locs(proc.stderr):
            if loc not in error_locs:
                error_locs.append(loc)

    return proc.returncode == 0, binaries, error_locs, proc.stderr


def find_guard(
    entry: GuardEntry, binaries: list[CompiledTestBinary]
) -> tuple[CompiledTestBinary, str] | None:
    """Resolve the declared guard to one binary and one exact libtest selector.

    Every candidate is source-backed and must register the exact name in its
    terse list: unit guards come from the guard crate's lib/bin targets, a direct
    path needs a test target built from that very file (never a stem look-alike),
    and a moved top-level `tests/foo.rs::case` needs `foo::case` in a
    `tests/*/main.rs` suite beside the file. Zero or several matches is unresolved.
    """
    same_crate = [b for b in binaries if b.package == entry.guard_crate]
    if entry.test_src_rel is None:
        candidates = [(b, entry.test_filter) for b in same_crate if b.target_kind in ("lib", "bin")]
    else:
        tests = [b for b in same_crate if b.target_kind == "test"]
        source = Path(entry.test_src_rel)
        candidates = [(b, entry.test_filter) for b in tests if b.src_rel == entry.test_src_rel]

        # In a shared Cargo target, tests/foo.rs becomes the module foo.
        # Matching a bare function name could credit an unrelated test.
        if source.parent == Path("tests"):
            qualified = f"{source.stem}::{entry.test_filter}"
            candidates += [
                (b, qualified)
                for b in tests
                if Path(b.src_rel).match("tests/*/main.rs")
                and (
                    (Path(b.cwd) / source).is_file()
                    or (Path(b.cwd) / b.src_rel).with_name(source.name).is_file()
                )
            ]

    matches = [(b, name) for b, name in candidates if name in b.test_names]
    return matches[0] if len(matches) == 1 else None


def parse_named_guard_outcome(output: str, returncode: int, exact_test: str) -> str:
    """Strictly judge ONLY the named guard test from libtest output.

    Returns one of: `"ok"`, `"FAILED"`, `"ignored"`, `"missing"`, `"crashed"`,
    `"inconclusive"`. Never counts an unrelated test failing as catching the break:
    `ok` needs a clean exit, and `crashed` needs the named test's own thread to be
    seen panicking or overflowing before the process died. A named `ok` with a
    nonzero exit, or a bare process death (e.g. a signal), is `inconclusive`.
    """
    m = re.search(
        rf"^test {re.escape(exact_test)}(?: - should panic)? \.\.\. (ok|FAILED|ignored)\b",
        output,
        re.MULTILINE,
    )
    has_summary = bool(re.search(r"^test result:\s+", output, re.MULTILINE))
    if m:
        status = m.group(1)
        if status == "ok" and returncode != 0:
            return "inconclusive"
        return status
    if re.search(r"^running 0 tests\b", output, re.MULTILINE):
        return "missing"
    if re.search(r"^running 1 test\b", output, re.MULTILINE) and returncode != 0 and not has_summary:
        attributed = re.search(
            rf"^thread '{re.escape(exact_test)}'(?: \(\d+\))? (?:panicked|has overflowed its stack)\b",
            output,
            re.MULTILINE,
        )
        return "crashed" if attributed else "inconclusive"
    return "missing"


def run_named_guard(
    binary: CompiledTestBinary, exact_test: str, break_id: str | None
) -> tuple[str, int, str]:
    """Run one exact test with `--exact --include-ignored` and optional `ONEIRON_GUARD_BREAK`."""
    env = dict(binary.env)
    if break_id is None:
        env.pop(ENV_SWITCH, None)
    else:
        env[ENV_SWITCH] = break_id
    p = subprocess.run(
        [binary.executable, exact_test, "--exact", "--include-ignored"],
        cwd=binary.cwd,
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        errors="replace",
    )
    status = parse_named_guard_outcome(p.stdout, p.returncode, exact_test)
    return status, p.returncode, p.stdout


def sum_test_counts(output: str) -> tuple[int, int, int]:
    """Sum `(passed, failed, ignored)` across every `test result:` line."""
    passed = failed = ignored = 0
    for p, f, ig in TEST_RESULT_RE.findall(output):
        passed += int(p)
        failed += int(f)
        ignored += int(ig)
    return passed, failed, ignored


# ---------------------------------------------------------------------------
# Applying breaks (combined switch and isolated single break)
# ---------------------------------------------------------------------------

def _apply_span_replacements(src: str, edits: list[tuple[int, int, str]]) -> str:
    """Apply non-overlapping `(start, end, replacement)` edits to `src`."""
    out = src
    for a, b, rep in sorted(edits, key=lambda x: x[0], reverse=True):
        out = out[:a] + rep + out[b:]
    return out


def _plan_combined_switch(
    scratch_members: dict[str, MemberInfo],
    crate_name: str,
    entries: list[GuardEntry],
    resolutions: dict[int, MatchResolution],
    one_by_one: bool,
) -> tuple[list[GuardEntry], list[GuardEntry], dict[Path, list[tuple[int, int, str, GuardEntry]]]]:
    """Partition `entries` into `(combined_entries, isolated_entries, edits_by_file)`."""
    if one_by_one:
        return [], list(entries), {}
    member = scratch_members[crate_name]
    if _crate_is_no_std(member.abs_dir):
        return [], list(entries), {}

    combined: list[GuardEntry] = []
    isolated: list[GuardEntry] = []
    edits_by_file: dict[Path, list[tuple[int, int, str, GuardEntry]]] = {}
    used_spans_by_file: dict[Path, list[tuple[int, int]]] = {}

    for entry in entries:
        res = resolutions[entry.index]
        if (
            not res.ok
            or res.is_const_fn
            or not entry.fn_spec
            or _guard_test_clears_env(scratch_members, entry)
        ):
            isolated.append(entry)
            continue
        fpath = (member.abs_dir / entry.rel_file).resolve()
        src = fpath.read_text(encoding="utf-8")
        # Check overlap with already-scheduled breaks in the same file
        existing = used_spans_by_file.get(fpath, [])
        if any(not (b <= ea or a >= eb) for a, b in res.spans for ea, eb in existing):
            isolated.append(entry)
            continue
        site_edits: list[tuple[int, int, str, GuardEntry]] = []
        ok_all = True
        for a, b in res.spans:
            rewritten = rewrite_for_combined_switch(
                src[a:b], entry.new_code, entry.break_kind, entry.break_id
            )
            if rewritten is None:
                ok_all = False
                break
            site_edits.append((a, b, rewritten, entry))
        if not ok_all:
            isolated.append(entry)
            continue
        combined.append(entry)
        edits_by_file.setdefault(fpath, []).extend(site_edits)
        used_spans_by_file.setdefault(fpath, []).extend(res.spans)

    return combined, isolated, edits_by_file


def _apply_isolated_break(
    editor: ScratchEditor, member: MemberInfo, entry: GuardEntry, res: MatchResolution
) -> Path:
    fpath = (member.abs_dir / entry.rel_file).resolve()
    src = fpath.read_text(encoding="utf-8")
    if entry.break_kind == "replace":
        rep = entry.new_code
    else:
        rep = ""
    mutated = _apply_span_replacements(src, [(a, b, rep) for a, b in res.spans])
    editor.write_text_mutated(fpath, mutated)
    return fpath


def _needed_tests_map(entries: list[GuardEntry]) -> dict[str, set[str]]:
    needed: dict[str, set[str]] = {}
    for e in entries:
        s = needed.setdefault(e.guard_crate, set())
        if e.guard_kind == "integration" and e.test_src_rel:
            s.add(e.test_src_rel)
    return needed


def _run_isolated_entry(
    scratch_root: Path,
    scratch_members: dict[str, MemberInfo],
    editor: ScratchEditor,
    crate_name: str,
    entry: GuardEntry,
    res: MatchResolution,
    unifier: str | None,
    target_dir: Path,
    repeats: int,
    plain_identity: GuardIdentity | None,
    verbose: bool,
) -> GuardRunResult:
    member = scratch_members[crate_name]
    editor.set_pruned_tests(scratch_members, _needed_tests_map([entry]))

    # Step 1: Plain check (if not already verified on plain tree)
    if plain_identity is None:
        ok, binaries, _errs, stderr = build_test_binaries(
            scratch_root, scratch_members, [entry.guard_crate], unifier, target_dir, verbose
        )
        if not ok:
            return GuardRunResult(
                entry=entry,
                mode="isolated",
                passed=False,
                reason=f"plain build failed:\n{stderr[-600:]}",
            )
        guard = find_guard(entry, binaries)
        if guard is None:
            return GuardRunResult(
                entry=entry,
                mode="isolated",
                passed=False,
                reason=f"named guard `{entry.guard}` not found in compiled test binaries",
            )
        status, _rc, out = run_named_guard(*guard, break_id=None)
        if status != "ok":
            return GuardRunResult(
                entry=entry,
                mode="isolated",
                passed=False,
                reason=f"plain run was `{status}` (expected `ok`)\n{out[-400:]}",
            )
        plain_identity = guard_identity(*guard)

    # Step 2: Apply unconditional break, build, run N times
    fpath = _apply_isolated_break(editor, member, entry, res)
    try:
        ok, binaries, _errs, stderr = build_test_binaries(
            scratch_root, scratch_members, [entry.guard_crate], unifier, target_dir, verbose
        )
        if not ok:
            return GuardRunResult(
                entry=entry,
                mode="isolated",
                passed=False,
                plain_ok=True,
                repeats=repeats,
                reason=f"broken build failed to compile:\n{stderr[-600:]}",
            )
        guard = find_guard(entry, binaries)
        if guard is None:
            return GuardRunResult(
                entry=entry,
                mode="isolated",
                passed=False,
                plain_ok=True,
                repeats=repeats,
                reason=f"named guard `{entry.guard}` missing after break",
            )
        drift = identity_drift(plain_identity, guard_identity(*guard))
        if drift:
            return GuardRunResult(
                entry=entry,
                mode="isolated",
                passed=False,
                plain_ok=True,
                repeats=repeats,
                reason=f"inconclusive: guard resolved differently after break ({drift})",
            )
        reds = 0
        last_status = ""
        for _ in range(repeats):
            status, _rc, _out = run_named_guard(*guard, break_id=None)
            last_status = status
            if status in ("FAILED", "crashed"):
                reds += 1
            else:
                break
        if reds == repeats:
            return GuardRunResult(
                entry=entry,
                mode="isolated",
                passed=True,
                plain_ok=True,
                break_reds=reds,
                repeats=repeats,
            )
        return GuardRunResult(
            entry=entry,
            mode="isolated",
            passed=False,
            plain_ok=True,
            break_reds=reds,
            repeats=repeats,
            reason=f"named guard did not stay red under break ({reds}/{repeats} red; got `{last_status}`)",
        )
    finally:
        editor.restore_file(fpath, preserve_mtime=False)


def check_crate_in_scratch(
    scratch_root: Path,
    scratch_members: dict[str, MemberInfo],
    editor: ScratchEditor,
    crate_name: str,
    entries: list[GuardEntry],
    unifier: str | None,
    target_dir: Path,
    repeats: int,
    one_by_one: bool,
    verbose: bool,
) -> list[GuardRunResult]:
    """Prove all selected `entries` of `crate_name` inside `scratch_root`."""
    member = scratch_members[crate_name]
    resolutions: dict[int, MatchResolution] = {}
    results: dict[int, GuardRunResult] = {}
    valid_entries: list[GuardEntry] = []

    for entry in entries:
        res = resolve_break(member.abs_dir, entry)
        resolutions[entry.index] = res
        if not res.ok:
            results[entry.index] = GuardRunResult(
                entry=entry, mode="list", passed=False, reason=f"stale break: {res.reason}"
            )
        else:
            valid_entries.append(entry)

    if not valid_entries:
        return [results[e.index] for e in entries]

    combined, isolated, edits_by_file = _plan_combined_switch(
        scratch_members, crate_name, valid_entries, resolutions, one_by_one
    )

    print(
        f"{crate_name}: {len(valid_entries)} guard(s) "
        f"({len(combined)} combined-switch, {len(isolated)} isolated)",
        flush=True,
    )

    # Phase 1: Combined one-build switch pass (with automatic compile-error demotion)
    plain_verified_ids: set[int] = set()
    plain_identities: dict[int, GuardIdentity] = {}
    if combined:
        attempt_combined = list(combined)
        attempt_edits = dict(edits_by_file)
        built_binaries: list[CompiledTestBinary] | None = None
        for retry in range(6):
            if not attempt_combined:
                break
            editor.set_pruned_tests(scratch_members, _needed_tests_map(attempt_combined))
            for fpath, file_edits in attempt_edits.items():
                src = fpath.read_text(encoding="utf-8")
                mutated = _apply_span_replacements(
                    src, [(a, b, rep) for a, b, rep, _e in file_edits]
                )
                editor.write_text_mutated(fpath, mutated)

            test_crates = sorted({e.guard_crate for e in attempt_combined})
            ok, binaries, err_locs, stderr = build_test_binaries(
                scratch_root, scratch_members, test_crates, unifier, target_dir, verbose
            )
            if ok:
                built_binaries = binaries
                break

            # Compile error in combined switch: demote offending files (or all) to isolated fallback.
            editor.restore_all_edits(preserve_mtime=False)
            if retry < 5 and err_locs:
                err_files = {fn for fn, _ln in err_locs}
                demoted: set[int] = set()
                demoted_files: list[str] = []
                for fpath, file_edits in attempt_edits.items():
                    rel_ws = os.path.relpath(fpath, scratch_root).replace(os.sep, "/")
                    if any(ef == rel_ws or rel_ws.endswith("/" + ef) or ef.endswith("/" + rel_ws) for ef in err_files):
                        demoted_files.append(rel_ws)
                        for _a, _b, _rep, e in file_edits:
                            demoted.add(e.index)
                if demoted and len(demoted) < len(attempt_combined):
                    detail = f" ({', '.join(sorted(demoted_files))})" if verbose else ""
                    print(
                        f"  note: combined switch demoted {len(demoted)} break(s) to isolated fallback{detail}",
                        flush=True,
                    )
                    for e in attempt_combined:
                        if e.index in demoted:
                            isolated.append(e)
                    attempt_combined = [e for e in attempt_combined if e.index not in demoted]
                    attempt_edits = {
                        fp: [x for x in fes if x[3].index not in demoted]
                        for fp, fes in attempt_edits.items()
                    }
                    attempt_edits = {fp: fes for fp, fes in attempt_edits.items() if fes}
                    continue

            print(
                f"  note: combined switch build fell back to isolated mode for {len(attempt_combined)} break(s)",
                flush=True,
            )
            if verbose:
                print(stderr[-600:], file=sys.stderr)
            isolated.extend(attempt_combined)
            attempt_combined = []
            break

        if built_binaries is not None and attempt_combined:
            try:
                for entry in attempt_combined:
                    guard = find_guard(entry, built_binaries)
                    if guard is None:
                        results[entry.index] = GuardRunResult(
                            entry=entry,
                            mode="combined",
                            passed=False,
                            repeats=repeats,
                            reason=f"named guard `{entry.guard}` not found in compiled test binaries",
                        )
                        continue
                    plain_status, _rc, plain_out = run_named_guard(*guard, break_id=None)
                    if plain_status != "ok":
                        results[entry.index] = GuardRunResult(
                            entry=entry,
                            mode="combined",
                            passed=False,
                            repeats=repeats,
                            reason=f"plain run was `{plain_status}` (expected `ok`)\n{plain_out[-400:]}",
                        )
                        continue
                    plain_verified_ids.add(entry.index)
                    plain_identities[entry.index] = guard_identity(*guard)

                    reds = 0
                    last_status = ""
                    for _ in range(repeats):
                        status, _rc, _out = run_named_guard(*guard, break_id=entry.break_id)
                        last_status = status
                        if status in ("FAILED", "crashed"):
                            reds += 1
                        else:
                            break
                    if reds == repeats:
                        results[entry.index] = GuardRunResult(
                            entry=entry,
                            mode="combined",
                            passed=True,
                            plain_ok=True,
                            break_reds=reds,
                            repeats=repeats,
                        )
                    elif reds == 0:
                        # Re-verify in isolated mode in case a subprocess cleared env vars.
                        isolated.append(entry)
                    else:
                        results[entry.index] = GuardRunResult(
                            entry=entry,
                            mode="combined",
                            passed=False,
                            plain_ok=True,
                            break_reds=reds,
                            repeats=repeats,
                            reason=(
                                f"flaky guard under break: only {reds}/{repeats} runs red "
                                f"(got `{last_status}`)"
                            ),
                        )
            finally:
                editor.restore_all_edits(preserve_mtime=False)

    # Phase 2: Isolated one-by-one pass for non-switchable or re-verified breaks
    # Deduplicate while preserving order
    seen_iso: set[int] = set()
    ordered_iso: list[GuardEntry] = []
    for e in isolated:
        if e.index not in seen_iso and e.index not in results:
            seen_iso.add(e.index)
            ordered_iso.append(e)

    # Batch plain verification for all unverified isolated entries in ONE build.
    need_plain = [e for e in ordered_iso if e.index not in plain_verified_ids]
    if need_plain:
        editor.set_pruned_tests(scratch_members, _needed_tests_map(need_plain))
        plain_crates = sorted({e.guard_crate for e in need_plain})
        ok, plain_bins, _errs, stderr = build_test_binaries(
            scratch_root, scratch_members, plain_crates, unifier, target_dir, verbose
        )
        if not ok:
            for e in need_plain:
                results[e.index] = GuardRunResult(
                    entry=e,
                    mode="isolated",
                    passed=False,
                    repeats=repeats,
                    reason=f"plain build failed:\n{stderr[-600:]}",
                )
        else:
            for e in need_plain:
                guard = find_guard(e, plain_bins)
                if guard is None:
                    results[e.index] = GuardRunResult(
                        entry=e,
                        mode="isolated",
                        passed=False,
                        repeats=repeats,
                        reason=f"named guard `{e.guard}` not found in compiled test binaries",
                    )
                    continue
                status, _rc, out = run_named_guard(*guard, break_id=None)
                if status != "ok":
                    results[e.index] = GuardRunResult(
                        entry=e,
                        mode="isolated",
                        passed=False,
                        repeats=repeats,
                        reason=f"plain run was `{status}` (expected `ok`)\n{out[-400:]}",
                    )
                else:
                    plain_verified_ids.add(e.index)
                    plain_identities[e.index] = guard_identity(*guard)

    for entry in ordered_iso:
        if entry.index in results:
            continue
        results[entry.index] = _run_isolated_entry(
            scratch_root=scratch_root,
            scratch_members=scratch_members,
            editor=editor,
            crate_name=crate_name,
            entry=entry,
            res=resolutions[entry.index],
            unifier=unifier,
            target_dir=target_dir,
            repeats=repeats,
            plain_identity=plain_identities.get(entry.index),
            verbose=verbose,
        )

    editor.restore_all_pruned()
    return [results[e.index] for e in entries]


# ---------------------------------------------------------------------------
# Commands: --list, normal check, --prove-contract, --self-test
# ---------------------------------------------------------------------------

def select_crates(
    members: dict[str, MemberInfo],
    by_rel_dir: dict[str, str],
    requested: list[str],
    all_flag: bool,
) -> list[str]:
    if all_flag:
        chosen = []
        for name, m in sorted(members.items()):
            notes = m.abs_dir / "NOTES.md"
            if notes.is_file() and SECTION_RE.search(notes.read_text(encoding="utf-8")):
                chosen.append(name)
        return chosen

    chosen = []
    for raw in requested:
        norm = raw.rstrip("/")
        if norm in members:
            name = norm
        elif norm in by_rel_dir:
            name = by_rel_dir[norm]
        else:
            raise ValueError(f"unknown workspace crate: {raw}")
        if name not in chosen:
            chosen.append(name)
    return chosen


def cmd_list(
    members: dict[str, MemberInfo],
    crate_names: list[str],
    only: str | None,
) -> int:
    total = ok_count = stale_count = 0
    parse_faults = 0

    for cname in crate_names:
        m = members[cname]
        entries, errors = parse_notes_guards(m)
        for err in errors:
            print(f"PARSE-ERROR {err}", file=sys.stderr)
            parse_faults += 1
        if not entries and not errors:
            print(f"STALE {cname}: no `## Five-Loss Guard List` entries found in NOTES.md", file=sys.stderr)
            stale_count += 1
            continue
        if only:
            entries = [e for e in entries if only in e.raw_line]
        for e in entries:
            total += 1
            res = resolve_break(m.abs_dir, e)
            fn_txt = f" ({e.fn_spec})" if e.fn_spec else ""
            if res.ok:
                ok_count += 1
                sites = f" [{len(res.spans)} sites]" if len(res.spans) > 1 else ""
                print(
                    f"OK    {e.crate} [{e.loss}] {e.guarantee} | "
                    f"guard={e.guard} | break={e.rel_file}{fn_txt}{sites}"
                )
            else:
                stale_count += 1
                print(
                    f"STALE {e.short_label} | guard={e.guard} | "
                    f"break={e.rel_file}{fn_txt}: {res.reason}"
                )

    print(
        f"listed {total} guarantee(s) across {len(crate_names)} crate(s): "
        f"{ok_count} valid, {stale_count} stale"
        + (f", {parse_faults} parse error(s)" if parse_faults else "")
    )
    return 0 if (stale_count == 0 and parse_faults == 0) else 1


def cmd_check(
    workspace_root: Path,
    members: dict[str, MemberInfo],
    crate_names: list[str],
    unifier: str | None,
    target_dir: Path,
    only: str | None,
    repeats: int,
    one_by_one: bool,
    verbose: bool,
) -> int:
    entries_by_crate: dict[str, list[GuardEntry]] = {}
    parse_faults = 0
    for cname in crate_names:
        entries, errors = parse_notes_guards(members[cname])
        for err in errors:
            print(f"PARSE-ERROR {err}", file=sys.stderr)
            parse_faults += 1
        if not entries and not errors:
            print(f"FAIL  {cname}: no `## Five-Loss Guard List` entries found in NOTES.md", file=sys.stderr)
            return 1
        if only:
            entries = [e for e in entries if only in e.raw_line]
        entries_by_crate[cname] = entries

    if parse_faults:
        return 1

    total_entries = sum(len(v) for v in entries_by_crate.values())
    if total_entries == 0:
        print(f"FAIL  no guard entries matched filter `--only {only}`", file=sys.stderr)
        return 1

    in_place = os.environ.get(ENV_IN_PLACE_COPY) == "1"
    tmp_dir: Path | None = None
    if in_place:
        scratch_root = workspace_root.resolve()
    else:
        tmp_dir = Path(tempfile.mkdtemp(prefix="check-guards-"))
        scratch_root = tmp_dir / "workspace"
        copy_workspace_to(workspace_root, scratch_root)

    try:
        scratch_members, _by_rel, scratch_unifier = load_workspace(scratch_root)
        _configure_fast_throwaway_profile(scratch_root, scratch_members)
        editor = ScratchEditor(scratch_root)
        all_results: list[GuardRunResult] = []
        try:
            for cname in crate_names:
                ents = entries_by_crate[cname]
                if not ents:
                    continue
                res_list = check_crate_in_scratch(
                    scratch_root=scratch_root,
                    scratch_members=scratch_members,
                    editor=editor,
                    crate_name=cname,
                    entries=ents,
                    unifier=scratch_unifier or unifier,
                    target_dir=target_dir,
                    repeats=repeats,
                    one_by_one=one_by_one,
                    verbose=verbose,
                )
                for r in res_list:
                    all_results.append(r)
                    if r.passed:
                        print(
                            f"PASS  [{r.mode}] {r.entry.crate} {r.entry.guard} "
                            f"(plain=ok, break=FAILED {r.break_reds}/{r.repeats})",
                            flush=True,
                        )
                    else:
                        print(
                            f"FAIL  [{r.mode}] {r.entry.short_label} | "
                            f"guard={r.entry.guard} | {r.reason}",
                            flush=True,
                        )
        finally:
            editor.restore_everything(preserve_mtime=False)

        passed = sum(1 for r in all_results if r.passed)
        failed = len(all_results) - passed
        print(f"checked {len(all_results)} guard(s): {passed} passed, {failed} failed", flush=True)
        return 0 if failed == 0 else 1
    finally:
        if tmp_dir is not None:
            shutil.rmtree(tmp_dir, ignore_errors=True)


# ---------------------------------------------------------------------------
# Contract proof (`--prove-contract <small-crate> <large-crate>`)
# ---------------------------------------------------------------------------

def _locate_test_fn(
    crate_dir: Path, entry: GuardEntry
) -> tuple[Path, int, int, int, bool] | None:
    """Locate `#[test] fn <name>` for `entry`.

    Returns `(file_path, test_attr_start, body_open, body_close, has_return_type)`.
    """
    fn_name = entry.test_filter.split("::")[-1]
    candidates: list[Path] = []
    if entry.guard_kind == "integration" and entry.test_src_rel:
        first = crate_dir / entry.test_src_rel
        if first.is_file():
            candidates.append(first)
        tests_dir = crate_dir / "tests"
        if tests_dir.is_dir():
            for p in sorted(tests_dir.rglob("*.rs")):
                if p not in candidates:
                    candidates.append(p)
    else:
        first = crate_dir / entry.rel_file
        if first.is_file():
            candidates.append(first)
        src_dir = crate_dir / "src"
        if src_dir.is_dir():
            for p in sorted(src_dir.rglob("*.rs")):
                if p not in candidates:
                    candidates.append(p)

    fn_pat = re.compile(r"\bfn\s+" + re.escape(fn_name) + r"\s*\(")
    for fp in candidates:
        src = fp.read_text(encoding="utf-8")
        masked = mask_rust(src)
        for m in fn_pat.finditer(masked):
            # Walk forward past params/return type to `{`
            i = m.end() - 1
            n = len(masked)
            dp = db = 0
            body_open = None
            while i < n:
                ch = masked[i]
                if ch == "(":
                    dp += 1
                elif ch == ")":
                    dp -= 1
                elif ch == "[":
                    db += 1
                elif ch == "]":
                    db -= 1
                elif ch == "{" and dp == 0 and db == 0:
                    body_open = i
                    break
                elif ch == ";" and dp == 0 and db == 0:
                    break
                i += 1
            if body_open is None:
                continue
            sig = masked[m.start() : body_open]
            has_ret = "->" in sig
            # Search backwards from `fn` across whitespace/modifiers/attributes for `#[test]`
            line_start = src.rfind("\n", 0, m.start()) + 1
            lookback_start = max(0, line_start - 400)
            prefix = masked[lookback_start : m.start()]
            # Restrict to after the last `}` or `;` so we stay on this item's attributes
            last_sep = max(prefix.rfind("}"), prefix.rfind(";"))
            if last_sep != -1:
                lookback_start += last_sep + 1
                prefix = masked[lookback_start : m.start()]
            tm = re.search(r"#\s*\[\s*(?:core::prelude::v1::)?test\s*\]", prefix)
            if not tm:
                continue
            attr_pos = lookback_start + tm.start()
            body_close = matching_close(masked, body_open)
            return fp, attr_pos, body_open, body_close, has_ret
    return None


def _pick_contract_probe(
    scratch_members: dict[str, MemberInfo], crate_name: str, entries: list[GuardEntry]
) -> tuple[GuardEntry, tuple[Path, int, int, int, bool]]:
    """Choose a clean, fast, same-crate combined-switch guard for contract assertions (a), (b), (c)."""
    member = scratch_members[crate_name]
    ranked: list[tuple[int, GuardEntry, tuple[Path, int, int, int, bool]]] = []
    for e in entries:
        if e.guard_crate != crate_name:
            continue
        res = resolve_break(member.abs_dir, e)
        if not res.ok or res.is_const_fn or not e.fn_spec:
            continue
        if _guard_test_clears_env(scratch_members, e):
            continue
        fpath = member.abs_dir / e.rel_file
        src = fpath.read_text(encoding="utf-8")
        a, b = res.spans[0]
        if rewrite_for_combined_switch(src[a:b], e.new_code, e.break_kind, e.break_id) is None:
            continue
        loc = _locate_test_fn(member.abs_dir, e)
        if loc is None:
            continue
        # Rank fastest rebuild targets first:
        # 0: standalone `src/bin/*.rs` unit test (never recompiles lib crate)
        # 1: integration test (never recompiles lib crate when mutating test file)
        # 2: `src/` unit test
        if e.rel_file.startswith("src/bin/") and e.guard_kind == "unit":
            prio = 0
        elif e.guard_kind == "integration":
            prio = 1
        else:
            prio = 2
        ranked.append((prio, e, loc))
    if not ranked:
        raise RuntimeError(f"could not find a probeable guard entry for `{crate_name}`")
    ranked.sort(key=lambda item: (item[0], item[1].index))
    _, entry, loc = ranked[0]
    return entry, loc


def _pick_contract_batch_only(
    scratch_members: dict[str, MemberInfo], crate_name: str, entries: list[GuardEntry]
) -> str | None:
    """For large crates (>10 entries), pick a `--only` substring covering multiple combined-switch breaks."""
    if len(entries) <= 10:
        return None
    member = scratch_members[crate_name]
    resolutions = {e.index: resolve_break(member.abs_dir, e) for e in entries}
    combined, _isolated, _edits = _plan_combined_switch(
        scratch_members, crate_name, entries, resolutions, one_by_one=False
    )
    combined_ids = {e.index for e in combined}

    candidates: set[str] = set()
    for e in combined:
        parts = e.rel_file.split("/")
        if len(parts) >= 3:
            candidates.add(f"{parts[0]}/{parts[1]}/")
        candidates.add(e.rel_file)

    best: tuple[tuple[int, int, int, str], str] | None = None
    for sub in sorted(candidates):
        matched = [e for e in entries if sub in e.raw_line]
        if len(matched) < 2:
            continue
        if any(e.index not in combined_ids for e in matched):
            continue
        if any(e.guard_crate != crate_name for e in matched):
            continue
        all_unit = 1 if all(e.guard_kind == "unit" for e in matched) else 0
        distinct_files = len({e.rel_file for e in matched})
        score = (all_unit, distinct_files, len(matched), sub)
        if best is None or score > best[0]:
            best = (score, sub)
    return best[1] if best else None


def _check_contract_c_ignored(output: str, test_filter: str) -> bool:
    """Verify `(c)` plain `cargo test` reported 1 ignored test for `test_filter`."""
    return (
        sum_test_counts(output) == (0, 0, 1)
        and re.search(
            rf"^test {re.escape(test_filter)}(?: - should panic)? \.\.\. ignored\b",
            output,
            re.MULTILINE,
        )
        is not None
    )


def _check_contract_a2_weakened(returncode: int, output: str, guarantee: str) -> str | None:
    """Verify `(a-2)` weakened guard passed plain and failed specifically for not staying red."""
    if returncode == 0:
        return "weakened guard was not caught!"
    if guarantee not in output:
        return f"output did not name guarantee `{guarantee}`"
    if "plain build failed" in output:
        return "weakened guard hit `plain build failed` instead of passing plain"
    if "plain run was" in output:
        return "weakened guard failed plain check (`plain run was`) instead of passing plain"
    if "did not stay red" not in output:
        return "output did not report weakened guard failed because it `did not stay red`"
    return None


def _check_contract_a1_combined(output: str) -> tuple[bool, int, int]:
    """Verify `(a-1)` planned and actually passed >= 2 `[combined]` guards."""
    m_sw = re.search(r"\((\d+) combined-switch,", output)
    planned = int(m_sw.group(1)) if m_sw else 0
    combined_passes = len(re.findall(r"^PASS\s+\[combined\]", output, re.MULTILINE))
    return (planned >= 2 and combined_passes >= 2), planned, combined_passes


def cmd_prove_contract(
    workspace_root: Path,
    target_dir: Path,
    small_crate: str,
    large_crate: str,
    verbose: bool,
) -> int:
    script = Path(__file__).resolve()
    members, by_rel_dir, unifier = load_workspace(workspace_root)
    crates = select_crates(members, by_rel_dir, [small_crate, large_crate], all_flag=False)

    tmp_dir = Path(tempfile.mkdtemp(prefix="check-guards-contract-"))
    scratch_root = tmp_dir / "workspace"
    print(f"[contract] preparing throwaway copy at {scratch_root}", flush=True)
    copy_workspace_to(workspace_root, scratch_root)

    try:
        scratch_members, _by_rel, scratch_unifier = load_workspace(scratch_root)
        _configure_fast_throwaway_profile(scratch_root, scratch_members)
        editor = ScratchEditor(scratch_root)
        active_unifier = scratch_unifier or unifier

        base_env = dict(os.environ)
        base_env["CARGO_TARGET_DIR"] = str(target_dir)
        base_env["CARGO_TERM_COLOR"] = "never"
        base_env["RUST_MIN_STACK"] = _min_stack_bytes()
        base_env.pop(ENV_SWITCH, None)

        in_place_env = dict(base_env)
        in_place_env[ENV_IN_PLACE_COPY] = "1"

        for idx_c, cname in enumerate(crates):
            is_large = idx_c == 1
            member = scratch_members[cname]
            entries, errors = parse_notes_guards(member)
            if errors or not entries:
                print(f"[contract FAIL] {cname}: could not parse guard list ({errors})", file=sys.stderr)
                return 1
            probe, (test_fp, attr_pos, body_open, body_close, has_ret) = _pick_contract_probe(
                scratch_members, cname, entries
            )
            batch_only = _pick_contract_batch_only(scratch_members, cname, entries) if is_large else None
            print(
                f"\n=== Contract proof for `{cname}` ({len(entries)} listed guard(s); "
                f"probe=`{probe.guard}`"
                + (f"; batch `--only {batch_only}`" if batch_only else "")
                + ") ===",
                flush=True,
            )

            # ---- (b) Stale source line rejected by --list (no Cargo) ----
            src_fp = (member.abs_dir / probe.rel_file).resolve()
            res_probe = resolve_break(member.abs_dir, probe)
            assert res_probe.ok
            orig_src = src_fp.read_text(encoding="utf-8")
            stale_src = _apply_span_replacements(
                orig_src, [(a, b, "/* stale_break_probe */") for a, b in res_probe.spans]
            )
            editor.write_text_mutated(src_fp, stale_src)
            try:
                p_list = subprocess.run(
                    [
                        sys.executable, "-I", str(script),
                        "--workspace", str(scratch_root),
                        cname, "--list",
                    ],
                    env=base_env,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.STDOUT,
                    text=True,
                    errors="replace",
                )
            finally:
                editor.restore_file(src_fp, preserve_mtime=True)

            if p_list.returncode == 0:
                print(f"[contract (b) FAIL] {cname}: --list exited 0 despite stale break", file=sys.stderr)
                print(p_list.stdout, file=sys.stderr)
                return 1
            if probe.guarantee not in p_list.stdout and probe.guard not in p_list.stdout:
                print(f"[contract (b) FAIL] {cname}: --list output did not name stale line", file=sys.stderr)
                print(p_list.stdout, file=sys.stderr)
                return 1
            print(f"[contract (b) OK] {cname}: stale source line rejected by --list (exit {p_list.returncode}) and named", flush=True)

            # ---- (c) #[ignore = "slow guard"] ignored by plain cargo test, proved by check_guards.py ----
            # Run (c) and (a-2) while the library crate is plain so a bin/integration probe avoids
            # recompiling the main library between steps.
            orig_test_src = test_fp.read_text(encoding="utf-8")
            line_start = orig_test_src.rfind("\n", 0, attr_pos) + 1
            indent = re.match(r"[ \t]*", orig_test_src[line_start:attr_pos]).group(0)
            ignored_src = (
                orig_test_src[:attr_pos]
                + f'#[ignore = "slow guard"]\n{indent}'
                + orig_test_src[attr_pos:]
            )
            editor.write_text_mutated(test_fp, ignored_src)
            editor.set_pruned_tests(scratch_members, _needed_tests_map([probe]))
            try:
                cargo_cmd = [*GUARD_CARGO, "--tests", "--locked", "-p", cname]
                if active_unifier:
                    cargo_cmd += ["-p", active_unifier]
                cargo_cmd += ["--", probe.test_filter, "--exact"]
                p_ign = subprocess.run(
                    cargo_cmd,
                    cwd=scratch_root,
                    env=base_env,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.STDOUT,
                    text=True,
                    errors="replace",
                )
                if p_ign.returncode != 0:
                    print(f"[contract (c) FAIL] {cname}: plain cargo test failed:\n{p_ign.stdout[-600:]}", file=sys.stderr)
                    return 1
                passed_c, failed_c, ignored_c = sum_test_counts(p_ign.stdout)
                if not _check_contract_c_ignored(p_ign.stdout, probe.test_filter):
                    print(
                        f"[contract (c) FAIL] {cname}: expected plain cargo test to report "
                        f"`0 passed; 0 failed; 1 ignored` for `{probe.test_filter}`, "
                        f"got ({passed_c}, {failed_c}, {ignored_c})",
                        file=sys.stderr,
                    )
                    print(p_ign.stdout[-600:], file=sys.stderr)
                    return 1

                editor.restore_all_pruned()
                p_cg = subprocess.run(
                    [
                        sys.executable, "-I", str(script),
                        "--workspace", str(scratch_root),
                        "--target-dir", str(target_dir),
                        cname, "--only", probe.guard,
                    ],
                    env=in_place_env,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.STDOUT,
                    text=True,
                    errors="replace",
                )
            finally:
                editor.restore_everything(preserve_mtime=False)

            if p_cg.returncode != 0:
                print(
                    f"[contract (c) FAIL] {cname}: check_guards.py failed on #[ignore] guard:\n{p_cg.stdout}",
                    file=sys.stderr,
                )
                return 1
            if "plain=ok, break=FAILED" not in p_cg.stdout:
                print(
                    f"[contract (c) FAIL] {cname}: check_guards.py did not confirm plain=ok and break=FAILED",
                    file=sys.stderr,
                )
                return 1
            print(
                f"[contract (c) OK] {cname}: plain cargo test ignored it "
                f"(0 passed; 0 failed; 1 ignored); check_guards.py proved plain=ok & break=FAILED",
                flush=True,
            )

            # ---- (a-2) Taking out one guard exits non-zero and names the guarantee ----
            empty_body = "{ Ok(()) }" if has_ret else "{}"
            weakened_src = orig_test_src[:body_open] + empty_body + orig_test_src[body_close + 1 :]
            editor.write_text_mutated(test_fp, weakened_src)
            try:
                p_a2 = subprocess.run(
                    [
                        sys.executable, "-I", str(script),
                        "--workspace", str(scratch_root),
                        "--target-dir", str(target_dir),
                        cname, "--only", probe.guard,
                    ],
                    env=in_place_env,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.STDOUT,
                    text=True,
                    errors="replace",
                )
            finally:
                editor.restore_file(test_fp, preserve_mtime=False)

            a2_err = _check_contract_a2_weakened(p_a2.returncode, p_a2.stdout, probe.guarantee)
            if a2_err is not None:
                print(f"[contract (a-2) FAIL] {cname}: {a2_err}", file=sys.stderr)
                print(p_a2.stdout, file=sys.stderr)
                return 1
            print(
                f"[contract (a-2) OK] {cname}: removed guard rejected (exit {p_a2.returncode}) "
                f"and named guarantee",
                flush=True,
            )

            # ---- (a-1) Plain tree passes (exit 0), proving combined switch end-to-end ----
            cmd_a1 = [
                sys.executable, "-I", str(script),
                "--workspace", str(scratch_root),
                "--target-dir", str(target_dir),
                cname,
            ]
            if batch_only:
                cmd_a1 += ["--only", batch_only]
            if verbose:
                cmd_a1.append("--verbose")
            p_a1 = subprocess.run(
                cmd_a1,
                env=in_place_env,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                errors="replace",
            )
            print(p_a1.stdout, end="", flush=True)
            if p_a1.returncode != 0:
                print(f"[contract (a-1) FAIL] {cname}: plain tree check exited {p_a1.returncode}", file=sys.stderr)
                return 1
            if is_large:
                ok_comb, planned_sw, combined_passes = _check_contract_a1_combined(p_a1.stdout)
                if not ok_comb:
                    print(
                        f"[contract (a-1) FAIL] {cname}: expected combined one-build switch path to run "
                        f"and pass >= 2 guards (planned={planned_sw}, passed [combined]={combined_passes})",
                        file=sys.stderr,
                    )
                    return 1
            print(f"[contract (a-1) OK] {cname}: plain tree passed (exit 0)", flush=True)

        print(f"\nprove-contract OK: {', '.join(crates)}", flush=True)
        return 0
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)


# ---------------------------------------------------------------------------
# Self-test (no Cargo)
# ---------------------------------------------------------------------------

def cmd_self_test() -> int:
    # 1. Rust masking (nested block comments, raw strings, char literals, lifetimes)
    sample = (
        'fn f<\'a>(x: &\'a str) {\n'
        '    let c = \'{\'; let q = \'\\\'\'; // comment with "}\n'
        '    let s = r#"/* not a comment */ // still string"#;\n'
        '    /* outer /* inner */ still outer */ let ok = 1;\n'
        '}\n'
    )
    m_full = mask_rust(sample)
    m_cmt = mask_comments_only(sample)
    assert len(m_full) == len(sample) and len(m_cmt) == len(sample)
    assert "not a comment" not in m_full and "not a comment" in m_cmt
    assert "still outer" not in m_full and "still outer" not in m_cmt
    assert "'a" in m_full
    assert balanced_delimiters(sample)

    # 2. Bullet parser & break forms (replace, delete_line, delete_arm, cross-crate, no-fn)
    with tempfile.TemporaryDirectory(prefix="cg-selftest-") as td:
        root = Path(td)
        (root / "Cargo.toml").write_text(
            '[workspace]\nmembers = ["crates/*"]\n', encoding="utf-8"
        )
        cdir = root / "crates" / "demo-crate"
        (cdir / "src").mkdir(parents=True)
        (cdir / "Cargo.toml").write_text(
            '[package]\nname = "demo-crate"\nversion = "0.1.0"\nedition = "2024"\n',
            encoding="utf-8",
        )
        (cdir / "src" / "lib.rs").write_text(
            'pub const LIMIT: usize = 10;\n'
            'pub const fn cfn(x: bool) -> bool { if x { true } else { false } }\n'
            'pub struct Foo;\n'
            'impl Foo {\n'
            '    pub fn check(&self, empty: bool, a: bool, b: bool) -> bool {\n'
            '        // if empty {\n'
            '        if empty {\n'
            '            return false;\n'
            '        }\n'
            '        let kept = [a, b].into_iter().filter(|x| *x && a);\n'
            '        kept.count() > 0\n'
            '    }\n'
            '}\n'
            'pub fn other(empty: bool) -> bool {\n'
            '    if empty { return true; }\n'
            '    false\n'
            '}\n',
            encoding="utf-8",
        )
        (cdir / "NOTES.md").write_text(
            "# Demo\n\n## Five-Loss Guard List (break-to-prove)\n\n"
            "- **read/write beyond grant**: empty input is refused. "
            "Guard: `tests/demo.rs::empty_refused`. "
            "Break: in `src/lib.rs`, `Foo::check`, `if empty {` becomes `if false {`.\n"
            "- **secret leaves**: cross-crate check works. "
            "Guard: `tests/gate/main.rs::sub::cross_test` (in `other-crate`). "
            "Break: in `src/lib.rs`, `LIMIT` becomes `LIMIT`.\n"
            "- **cash leaves**: deletion form parses. "
            "Guard: `mod_a::tests::del_test`. "
            "Break: in `src/lib.rs`, `Foo::check`, the line `return false;` is deleted.\n"
            "- **owner locked out**: arm deletion parses. "
            "Guard: `mod_a::tests::arm_test`. "
            "Break: in `src/lib.rs`, `cfn`, the arm `if x { true }` is deleted.\n",
            encoding="utf-8",
        )
        members, by_rel, _u = load_workspace(root)
        assert "demo-crate" in members and by_rel["crates/demo-crate"] == "demo-crate"
        entries, errs = parse_notes_guards(members["demo-crate"])
        assert not errs and len(entries) == 4
        assert entries[0].guard_kind == "integration" and entries[0].test_src_rel == "tests/demo.rs"
        assert entries[1].guard_crate == "other-crate" and entries[1].test_src_rel == "tests/gate/main.rs"
        assert entries[1].test_filter == "sub::cross_test"
        assert entries[2].break_kind == "delete_line" and entries[2].guard_kind == "unit"
        assert entries[3].break_kind == "delete_arm"

        # Two suites may export a same-named function. Only a unique qualified
        # registration can satisfy a guard after a move.
        def suite(name: str, test: str) -> CompiledTestBinary:
            binary = CompiledTestBinary(
                "demo-crate", name, "test", f"tests/{name}/main.rs", "", str(cdir), {}
            )
            binary.test_names = {test}
            return binary

        first = suite("first", "demo::empty_refused")
        other = suite("other", "elsewhere::empty_refused")
        assert find_guard(entries[0], [first]) is None
        (cdir / "tests").mkdir()
        (cdir / "tests" / "demo.rs").touch()
        assert find_guard(entries[0], [other]) is None
        assert find_guard(entries[0], [other, first]) == (first, "demo::empty_refused")
        duplicate = suite("duplicate", "demo::empty_refused")
        assert find_guard(entries[0], [first, duplicate]) is None

        # Direct paths need a target built from that very file that lists the name.
        def direct(target: str, src_rel: str, names: set[str]) -> CompiledTestBinary:
            binary = CompiledTestBinary("demo-crate", target, "test", src_rel, "", str(cdir), {})
            binary.test_names = names
            return binary

        # Cross-source stem collision: a `demo` target built from another file.
        look_alike = direct("demo", "tests/other.rs", {"empty_refused"})
        assert find_guard(entries[0], [look_alike]) is None
        # Empty-binary shadowing: a stale source match must not hide the live one.
        stale = direct("demo", "tests/demo.rs", set())
        live = direct("demo", "tests/demo.rs", {"empty_refused"})
        assert find_guard(entries[0], [stale, live]) == (live, "empty_refused")
        assert find_guard(entries[0], [stale]) is None
        assert find_guard(entries[0], [live, direct("demo", "tests/demo.rs", {"empty_refused"})]) is None
        # A direct and a moved registration together are ambiguous, not first-wins.
        assert find_guard(entries[0], [live, first]) is None

        # Identity drift between the plain and broken builds is reported.
        plain_id = guard_identity(live, "empty_refused")
        assert identity_drift(plain_id, guard_identity(live, "empty_refused")) == ""
        drift = identity_drift(plain_id, guard_identity(first, "demo::empty_refused"))
        assert "source `tests/demo.rs` -> `tests/first/main.rs`" in drift and "name" in drift

        # Function scoping disambiguates `if empty {` (present in both Foo::check and other, plus comment!)
        r0 = resolve_break(cdir, entries[0])
        assert r0.ok and len(r0.spans) == 1 and not r0.is_const_fn
        # `cfn` is detected as const fn
        r3 = resolve_break(cdir, entries[3])
        assert r3.ok and r3.is_const_fn

        # Stale detection via cmd_list: modify `if empty {` -> `if is_empty {`
        (cdir / "NOTES.md").write_text(
            "## Five-Loss Guard List (break-to-prove)\n\n"
            "- **read/write beyond grant**: empty input is refused. "
            "Guard: `tests/demo.rs::empty_refused`. "
            "Break: in `src/lib.rs`, `Foo::check`, `if empty {` becomes `if false {`.\n",
            encoding="utf-8",
        )
        import contextlib, io
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            assert cmd_list(members, ["demo-crate"], only=None) == 0
        orig = (cdir / "src" / "lib.rs").read_text(encoding="utf-8")
        # Mutating ONLY the comment still leaves the real code valid (proving comments are masked!)
        (cdir / "src" / "lib.rs").write_text(orig.replace("// if empty {", "// commented", 1), encoding="utf-8")
        with contextlib.redirect_stdout(io.StringIO()):
            assert cmd_list(members, ["demo-crate"], only=None) == 0
        # Mutating the real code makes the break stale and names the line!
        (cdir / "src" / "lib.rs").write_text(orig.replace("if empty {", "if is_empty {"), encoding="utf-8")
        stale_buf = io.StringIO()
        with contextlib.redirect_stdout(stale_buf):
            assert cmd_list(members, ["demo-crate"], only=None) == 1
        assert "STALE" in stale_buf.getvalue() and "empty input is refused" in stale_buf.getvalue()

    # 3. Combined-switch Rust rewriter cases
    sw = _switch_cond("b1")
    assert rewrite_for_combined_switch("if x > 0 {", "if false {", "replace", "b1") == (
        f"if if {sw} {{ (false) }} else {{ (x > 0) }} {{"
    )
    assert rewrite_for_combined_switch(
        "if unsafe { close_range(3, u32::MAX, 4) } != 0 {",
        "if unsafe { 0 } != 0 {",
        "replace",
        "b1",
    ) == f"if if {sw} {{ (unsafe {{ 0 }} != 0) }} else {{ (unsafe {{ close_range(3, u32::MAX, 4) }} != 0) }} {{"
    assert rewrite_for_combined_switch("} else if a && b {", "} else if false {", "replace", "b1") == (
        f"}} else if if {sw} {{ (false) }} else {{ (a && b) }} {{"
    )
    assert rewrite_for_combined_switch("if cond", "if false", "replace", "b1") == (
        f"if (if {sw} {{ (false) }} else {{ (cond) }})"
    )
    assert rewrite_for_combined_switch(
        "if let Some(v) = f(x) {", "if let Some(v) = f(x).filter(|_| false) {", "replace", "b1"
    ) == f"if let Some(v) = (if {sw} {{ (f(x).filter(|_| false)) }} else {{ (f(x)) }}) {{"
    assert rewrite_for_combined_switch(
        '"seal" if side == Owners => do_seal(),', '"seal" => do_seal(),', "replace", "b1"
    ) == f'"seal" if if {sw} {{ (true) }} else {{ (side == Owners) }} => do_seal(),'
    assert rewrite_for_combined_switch(
        "Some(read) => read.check(x)?,", "Some(_read) => x,", "replace", "b1"
    ) == f"Some(read) => {{ if {sw} {{ (x) }} else {{ (read.check(x)?) }} }},"
    assert rewrite_for_combined_switch(
        ".filter(|f| f.ok())", ".filter(|_| true)", "replace", "b1"
    ) == f".filter(|f| {{ if {sw} {{ (true) }} else {{ (f.ok()) }} }})"
    assert rewrite_for_combined_switch(
        "let f = |a: i32| a > 0;", "let f = |_a: i32| true;", "replace", "b1"
    ) == f"let f = |a: i32| {{ if {sw} {{ (true) }} else {{ (a > 0) }} }};"
    assert rewrite_for_combined_switch(
        "let a = foo(); let b = bar();", "let a = baz(); let b: i32 = 0;", "replace", "b1"
    ) == f"let (a, b) = if {sw} {{ let a = baz(); let b: i32 = 0; (a, b) }} else {{ let a = foo(); let b = bar(); (a, b) }};"
    assert rewrite_for_combined_switch(
        "ensure!(ok);", "let _ = ok;", "replace", "b1"
    ) == f"if {sw} {{ let _ = ok; }} else {{ ensure!(ok); }}"
    assert rewrite_for_combined_switch("|| check()", "|| false", "replace", "b1") == (
        f"|| (if {sw} {{ (false) }} else {{ (check()) }})"
    )
    assert rewrite_for_combined_switch('(x == "a"', '(true || x == "a"', "replace", "b1") == (
        f'((if {sw} {{ (true || x == "a") }} else {{ (x == "a") }})'
    )
    assert rewrite_for_combined_switch("return Ok(());", "", "delete_line", "b1") == (
        f"if !({sw}) {{ return Ok(()); }}"
    )
    assert rewrite_for_combined_switch("|| bad()", "", "delete_line", "b1") == (
        f"|| (!({sw}) && (bad()))"
    )
    # Non-switchable fallback cases MUST return None
    assert rewrite_for_combined_switch('.current_dir("/")', "", "delete_line", "b1") is None
    assert rewrite_for_combined_switch('| "grant.take_back"', "", "delete_line", "b1") is None
    assert rewrite_for_combined_switch("let _wipe = Wipe;", "", "delete_line", "b1") is None
    assert rewrite_for_combined_switch("Ok(x) => Err(x),", "", "delete_arm", "b1") is None
    assert rewrite_for_combined_switch("let (a, b) = mix(a, b);", "let (a, b) = (a, b);", "replace", "b1") is None
    assert rewrite_for_combined_switch("let (_g1, _g2) = acquire();", "", "delete_line", "b1") is None
    assert rewrite_for_combined_switch("let (_g1, _g2) = acquire();", "", "replace", "b1") is None
    assert rewrite_for_combined_switch("let (_g1, _g2) = acquire();", "();", "replace", "b1") is None
    assert rewrite_for_combined_switch("let Foo { x, y } = make();", "let Foo { x, y } = fake();", "replace", "b1") is None
    assert rewrite_for_combined_switch(
        "let Some(x) = opt else { return; };", "let Some(x) = Some(0) else { return; };", "replace", "b1"
    ) is None

    # 3b. Stderr error extractor ignores warnings and captures error blocks
    sample_stderr = (
        "warning: unused variable\n --> src/warn_only.rs:12:5\n\n"
        "error[E0308]: mismatched types\n --> hosts/node/src/clock/mod.rs:1405:10\n"
    )
    assert _parse_stderr_error_locs(sample_stderr) == [("hosts/node/src/clock/mod.rs", 1405)]

    # 3c. Throwaway profile tuner skips LLVM opt on heavy workspace crates without touching "*"
    with tempfile.TemporaryDirectory(prefix="cg-prof-") as ptd:
        proot = Path(ptd)
        (proot / "Cargo.toml").write_text(
            '[workspace]\nmembers = ["hosts/*"]\n'
            '[profile.dev]\nopt-level = 1\n'
            '[profile.dev.package."*"]\nopt-level = 3\n',
            encoding="utf-8",
        )
        hdir = proot / "hosts" / "node"
        hdir.mkdir(parents=True)
        (hdir / "Cargo.toml").write_text(
            '[package]\nname = "host-node"\nversion = "0.1.0"\nedition = "2024"\n',
            encoding="utf-8",
        )
        pm, _, _ = load_workspace(proot)
        _configure_fast_throwaway_profile(proot, pm)
        tuned = tomllib.loads((proot / "Cargo.toml").read_text(encoding="utf-8"))
        assert tuned["profile"]["dev"]["package"]["*"]["opt-level"] == 3
        assert tuned["profile"]["dev"]["package"]["host-node"]["opt-level"] == 0
        assert tuned["profile"]["dev"]["package"]["host-node"]["debug"] == 0

    # 4. Strict named-guard outcome parser (unrelated test failure MUST NOT count!)
    unrelated_fail = (
        "running 2 tests\n"
        "test other_test ... FAILED\n"
        "test my::named_guard ... ok\n"
        "test result: FAILED. 1 passed; 1 failed; 0 ignored;\n"
    )
    # A named `ok` with a nonzero exit is not a clean pass (nor a catch).
    assert parse_named_guard_outcome(unrelated_fail, 101, "my::named_guard") == "inconclusive"
    assert parse_named_guard_outcome(
        "running 1 test\ntest my::named_guard ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;\n",
        1,
        "my::named_guard",
    ) == "inconclusive"
    # A process death is credited only when the named test's own thread is seen dying.
    assert parse_named_guard_outcome(
        "running 1 test\nfatal runtime error: abort\n",
        -6,
        "my::named_guard",
    ) == "inconclusive"
    assert parse_named_guard_outcome("running 1 test\n", -9, "my::named_guard") == "inconclusive"
    assert parse_named_guard_outcome(
        "running 1 test\n\nthread 'my::other' (7) panicked at src/lib.rs:1:1:\nboom\n",
        134,
        "my::named_guard",
    ) == "inconclusive"
    assert parse_named_guard_outcome(
        "running 1 test\n\nthread 'my::named_guard' (7) has overflowed its stack\n"
        "fatal runtime error: stack overflow, aborting\n",
        134,
        "my::named_guard",
    ) == "crashed"
    assert parse_named_guard_outcome(
        "running 1 test\n\nthread 'my::named_guard' panicked at src/lib.rs:1:1:\n"
        "panic in a destructor during cleanup\nthread caused non-unwinding panic. aborting.\n",
        -6,
        "my::named_guard",
    ) == "crashed"
    assert parse_named_guard_outcome(
        "running 1 test\ntest my::named_guard ... ok\n",
        -6,
        "my::named_guard",
    ) == "inconclusive"
    # Zero matches is missing, never a pass.
    assert parse_named_guard_outcome(
        "running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out\n",
        0,
        "my::named_guard",
    ) == "missing"
    assert parse_named_guard_outcome(
        "running 1 test\ntest other_test ... FAILED\ntest result: FAILED. 0 passed; 1 failed; 0 ignored;\n",
        101,
        "my::named_guard",
    ) == "missing"
    assert parse_named_guard_outcome(
        "running 1 test\ntest my::named_guard ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;\n",
        0,
        "my::named_guard",
    ) == "ok"
    assert parse_named_guard_outcome(
        "running 1 test\ntest my::named_guard ... FAILED\ntest result: FAILED. 0 passed; 1 failed; 0 ignored;\n",
        101,
        "my::named_guard",
    ) == "FAILED"
    assert parse_named_guard_outcome(
        "running 1 test\ntest my::named_guard ... ignored, slow guard\ntest result: ok. 0 passed; 0 failed; 1 ignored;\n",
        0,
        "my::named_guard",
    ) == "ignored"
    assert parse_named_guard_outcome(
        "running 1 test\ntest my::panic_guard - should panic ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;\n",
        0,
        "my::panic_guard",
    ) == "ok"
    assert parse_named_guard_outcome(
        "running 1 test\ntest my::panic_guard - should panic ... FAILED\ntest result: FAILED. 0 passed; 1 failed; 0 ignored;\n",
        101,
        "my::panic_guard",
    ) == "FAILED"
    assert parse_named_guard_outcome(
        "running 1 test\ntest my::panic_guard - should panic ... ignored, slow guard\ntest result: ok. 0 passed; 0 failed; 1 ignored;\n",
        0,
        "my::panic_guard",
    ) == "ignored"
    unrelated_fail_panic = (
        "running 2 tests\n"
        "test other_test ... FAILED\n"
        "test my::panic_guard - should panic ... ok\n"
        "test result: FAILED. 1 passed; 1 failed; 0 ignored;\n"
    )
    assert parse_named_guard_outcome(unrelated_fail_panic, 101, "my::panic_guard") == "inconclusive"
    assert sum_test_counts(
        "test result: ok. 0 passed; 0 failed; 0 ignored;\n"
        "test result: ok. 0 passed; 0 failed; 1 ignored;\n"
    ) == (0, 0, 1)

    # 5. ScratchEditor.set_pruned_tests restores transitive helper modules when needed set changes
    with tempfile.TemporaryDirectory(prefix="cg-prune-") as ptd2:
        pr_root = Path(ptd2)
        (pr_root / "Cargo.toml").write_text('[workspace]\nmembers = ["crates/*"]\n', encoding="utf-8")
        pcdir = pr_root / "crates" / "prune-demo"
        (pcdir / "src").mkdir(parents=True)
        (pcdir / "tests").mkdir(parents=True)
        (pcdir / "Cargo.toml").write_text(
            '[package]\nname = "prune-demo"\nversion = "0.1.0"\nedition = "2024"\n',
            encoding="utf-8",
        )
        (pcdir / "src" / "lib.rs").write_text("", encoding="utf-8")
        (pcdir / "tests" / "a.rs").write_text("#[test]\nfn a() {}\n", encoding="utf-8")
        (pcdir / "tests" / "b.rs").write_text("mod fixture;\n#[test]\nfn b() { fixture::ok(); }\n", encoding="utf-8")
        (pcdir / "tests" / "fixture.rs").write_text("mod subhelper;\npub fn ok() { subhelper::go(); }\n", encoding="utf-8")
        (pcdir / "tests" / "subhelper.rs").write_text("pub fn go() {}\n", encoding="utf-8")
        pm2, _, _ = load_workspace(pr_root)
        ed2 = ScratchEditor(pr_root)
        ed2.set_pruned_tests(pm2, {"prune-demo": {"tests/a.rs"}})
        assert (pcdir / "tests" / "a.rs").is_file()
        assert not (pcdir / "tests" / "b.rs").exists()
        assert not (pcdir / "tests" / "fixture.rs").exists()
        assert not (pcdir / "tests" / "subhelper.rs").exists()
        ed2.set_pruned_tests(pm2, {"prune-demo": {"tests/b.rs"}})
        assert not (pcdir / "tests" / "a.rs").exists()
        assert (pcdir / "tests" / "b.rs").is_file()
        assert (pcdir / "tests" / "fixture.rs").is_file()
        assert (pcdir / "tests" / "subhelper.rs").is_file()
        ed2.restore_all_pruned()
        assert (pcdir / "tests" / "a.rs").is_file()
        assert (pcdir / "tests" / "b.rs").is_file()
        assert (pcdir / "tests" / "fixture.rs").is_file()
        assert (pcdir / "tests" / "subhelper.rs").is_file()

    # 6. Contract proof validators ((a-1) [combined] PASS lines, (a-2) did-not-stay-red, (c) should-panic)
    a1_fallback_only = (
        "core-secret: 3 guard(s) (3 combined-switch, 0 isolated)\n"
        "  note: combined switch build fell back to isolated mode for 3 break(s)\n"
        "PASS  [isolated] core-secret g1 (plain=ok, break=FAILED 1/1)\n"
        "PASS  [isolated] core-secret g2 (plain=ok, break=FAILED 1/1)\n"
        "PASS  [isolated] core-secret g3 (plain=ok, break=FAILED 1/1)\n"
    )
    assert not _check_contract_a1_combined(a1_fallback_only)[0]
    a1_real_combined = (
        "core-secret: 3 guard(s) (3 combined-switch, 0 isolated)\n"
        "PASS  [combined] core-secret g1 (plain=ok, break=FAILED 1/1)\n"
        "PASS  [combined] core-secret g2 (plain=ok, break=FAILED 1/1)\n"
        "PASS  [isolated] core-secret g3 (plain=ok, break=FAILED 1/1)\n"
    )
    assert _check_contract_a1_combined(a1_real_combined) == (True, 3, 2)

    assert _check_contract_a2_weakened(
        1,
        "FAIL  [isolated] demo (NOTES.md:1) [loss] must reject | guard=g | plain build failed:\nerror\n",
        "must reject",
    ) is not None
    assert _check_contract_a2_weakened(
        1,
        "FAIL  [combined] demo (NOTES.md:1) [loss] must reject | guard=g | plain run was `FAILED`\n",
        "must reject",
    ) is not None
    assert _check_contract_a2_weakened(
        1,
        "FAIL  [isolated] demo (NOTES.md:1) [loss] must reject | guard=g | "
        "named guard did not stay red under break (0/1 red; got `ok`)\n",
        "must reject",
    ) is None

    assert _check_contract_c_ignored(
        "running 1 test\ntest my::panic_guard - should panic ... ignored, slow guard\n"
        "test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out\n",
        "my::panic_guard",
    )

    print("check_guards self-test OK")
    return 0


# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------

def main(argv: list[str] | None = None) -> int:
    default_ws = str(Path(__file__).resolve().parent.parent)
    ap = argparse.ArgumentParser(add_help=False)
    ap.add_argument("crates", nargs="*")
    ap.add_argument("--all", action="store_true")
    ap.add_argument("--only", default=None)
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--repeats", type=int, default=1)
    ap.add_argument("--one-by-one", action="store_true")
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--prove-contract", nargs=2, metavar=("SMALL_CRATE", "LARGE_CRATE"))
    ap.add_argument("--workspace", default=default_ws)
    ap.add_argument("--target-dir", default=None)
    ap.add_argument("--verbose", "-v", action="store_true")
    ap.add_argument("--help", "-h", action="store_true")
    args = ap.parse_args(argv)

    if args.help:
        print(__doc__)
        return 0
    if args.repeats < 1:
        print("error: --repeats must be >= 1", file=sys.stderr)
        return 2
    if args.self_test:
        return cmd_self_test()

    ws_root = Path(args.workspace).resolve()
    target_dir = resolve_target_dir(ws_root, args.target_dir)

    if args.prove_contract:
        try:
            return cmd_prove_contract(
                ws_root, target_dir, args.prove_contract[0], args.prove_contract[1], args.verbose
            )
        except Exception as exc:
            print(f"error: {exc}", file=sys.stderr)
            return 1

    if not args.all and not args.crates:
        print("usage: check_guards.py [--all | <crate> ...] [--list] [--only SUB] [--repeats N] [--one-by-one]", file=sys.stderr)
        return 2

    try:
        members, by_rel_dir, unifier = load_workspace(ws_root)
        crate_names = select_crates(members, by_rel_dir, args.crates, args.all)
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2

    if not crate_names:
        print("error: no crates with a Five-Loss Guard List found", file=sys.stderr)
        return 1

    if args.list:
        return cmd_list(members, crate_names, args.only)

    return cmd_check(
        workspace_root=ws_root,
        members=members,
        crate_names=crate_names,
        unifier=unifier,
        target_dir=target_dir,
        only=args.only,
        repeats=args.repeats,
        one_by_one=args.one_by_one,
        verbose=args.verbose,
    )


if __name__ == "__main__":
    sys.exit(main())

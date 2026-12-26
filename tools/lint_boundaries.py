#!/usr/bin/env python3
"""Check the boundaries the design asks of a build of the core, by a scan of the workspace.

What it does
  The checks of DESIGN.md 4.4 (the paragraph on compiled code: "a check of which crates may depend
  on a network client, a payment client or the disk"), step 2 part 4.1 rule 1, the Store's notes
  (store-15, store-17) and the Secret's notes (secret-5), and the builders' rules:
  (a) HARD  outside the Gate's commit door (core-gate: src/commit.rs, src/lib.rs, src/open.rs), the Store's own crate, tests, proofs/ and hosts/, no
            code names `WriteHandle`, `Store::open*`, `open_in_memory`, `open_lmdb`, `apply_proved(`,
            or `.apply(` on a write handle;
  (b) HARD  `impl ... CommitProof for` appears only in the Store's crate (tests anywhere are listed
            as info);
  (c) HARD  no crate of Cargo.lock is a network client, an async runtime or a payment client (the
            deny list below), but for a network client in the host alone: one that only members
            under hosts/ and proofs/ (the test equipment that stands in for a far side) reach by a
            normal or build dependency, and that no other member names in its manifest (info
            line); no core or pack code uses `std::net`; only Store and Secret touch the
            disk (`std::fs`, `File::`, `OpenOptions`, ... in code, or a disk crate as a normal
            dependency);
  (d) soft  `unsafe` only inside an item under `#[allow(unsafe_code)]` with a reason (a comment on
            or just above the attribute, or a `SAFETY:` comment just above the `unsafe`);
  (e) HARD  no `todo!()`, `unimplemented!()` or `dbg!(` in code, tests included;
  (f) HARD  the one word that the builders' rules ban by name appears nowhere in core/, packs/, proofs/,
            hosts/, import/, tools/ or any *.md file of the workspace (any case, inside other words); the
            copied leaves (leaves/) keep the old engine's text and are not scanned for it; one named
            exception (card COMPLIANCE-SEED-WORD): in packs/pack-compliance/seed_v1.json a line that is
            nothing but the `requirement` field of a seed row QUOTES LAW, and the word there is an info
            line; the word in any other field, key or line of that file, and in every other file, is HARD;
  (g) soft  no `HashMap` or `HashSet` in a type that derives `Serialize` (or in an `impl Serialize`);
  (h) soft  no core or pack code reads a clock or random numbers (`SystemTime::now`,
            `Instant::now`, `getrandom`, `rand::`, ...), except Secret for random numbers; tests are
            exempt;
  (i) soft  rule 3 of ARCHITECTURE.md: no core crate below the Gate, and no pack, starts a thread
            or a process (`thread::spawn`, `thread::Builder`, `Command::new`).
  (j) HARD  only core-gate-tests opens the Gate's steps to its tests: the feature `opened_for_its_tests` of
            core-gate (its `opened!` items: the commit door, the core's own commit, `call::run` with an
            origin of the caller's choosing, the tick's steps, the judged state in `Gate`'s fields) is
            named in no manifest, no Rust file and no script under tools/ but core-gate's and
            core-gate-tests'; and no other member that depends on core-gate names one of those items or
            fields, in code and in tests, by its path, a brace or an alias of a `use`, a glob of a module that
            holds one, or a receiver bound to the Gate (`--self-test` runs the rule over fixed lines);
            `tools/probe_opened_items.sh` holds the same from the compiler's side, for a shipped build.
  Info lines: the core crates that touch the disk; files named tests*.rs that a plain `mod x;`
  compiles into the crate (they ship, so the test exemption of that file is wrong).

Arguments
  --workspace PATH   the workspace root (default: the folder above this tools folder)
  --json             print a JSON object instead of the table
  --self-test        rules (f) and (j) over fixed lines; no workspace read

Exit codes
  0  no hard rule broken    1  a hard rule (a, b, c, e, f, j) is broken    2  the workspace cannot be read

Limits
  A text scan, not the compiler's view. Comments and string literals are cut before (a) to (e),
  (g) to (i); test parts are cut as rust_workspace.py says (cfg(test) items and the files they pull
  in, tests*.rs, tests/ folders). It sees names, not types: a write handle reached through a type
  alias, a re-export under another name, or a method call on a value whose type is inferred
  escapes (a); `.apply(` is counted only when the receiver's name says write or handle or the
  argument starts with `Change`, so a renamed handle escapes and an unrelated `apply` on such a
  name is listed. (g) looks only inside the item that carries the derive: a field whose type is
  defined elsewhere and holds a HashMap, an alias, or `IndexMap` are not seen. (c) reads names,
  not what a crate does: a crate not on the list that opens sockets passes. Code generated by a
  macro or a build script is not seen by any rule. (j) knows the Gate's fields by a receiver whose name
  holds `gate` (`gate.folded`, `self.gate_b.store`) or by the one name only the Gate's state has
  (`.signing_key`); seven items whose words packs use for their own (`read_outside`, `read_state`, `vault_place`,
  ...) only in a file that names `core_gate`; `let g = &mut gate; g.machine = ..` escapes it, and the compiler refuses it in any
  build without the feature (`cargo test -p <member>`), which is where the feature does the closing.
  (f)'s exception reads the field, not the sense: a new seed row whose `requirement` uses the word in the
  pack's own voice passes; its second reading is the place that tells a quote from a use.
"""

from __future__ import annotations

import argparse
import json
import re
import signal
import sys
import tomllib
from collections import deque
from dataclasses import asdict, dataclass
from pathlib import Path

sys.dont_write_bytecode = True  # no __pycache__ beside the tools
sys.path.insert(0, str(Path(__file__).resolve().parent))
from rust_workspace import (  # noqa: E402
    RustFile, Workspace, default_workspace_root, fnmatch_any, item_end, mask_rust, matching_close)

HARD_RULES = frozenset("abcefj")

RULE_TITLES = {
    "a": "the Store's write handle and openers only in the Gate's commit door",
    "b": "impl CommitProof only in the Store",
    "c": "no network crate but in the host, no async runtime or payment crate; disk only in Store and Secret",
    "d": "unsafe only under #[allow(unsafe_code)] with a reason",
    "e": "no todo!(), unimplemented!(), dbg!(",
    "f": "the banned word",
    "g": "no HashMap or HashSet in a Serialize type",
    "h": "no clock and no random numbers below the host (Secret: random only)",
    "i": "nothing below the Gate starts a thread or a process",
    "j": "only core-gate-tests opens the Gate's steps and state (feature opened_for_its_tests)",
}

# (j) core-gate's items that are `pub` only under its feature OPENED_FEATURE (its `opened!` items and the fields of
# `Gate`), and the members that may turn the feature on or name them.
OPENED_FEATURE = "opened_for_its_tests"
OPENED_ALLOWED = frozenset({"core-gate", "core-gate-tests"})
OPENED_FEATURE_NAME = re.compile(r"\b" + OPENED_FEATURE + r"\b")
OPENED_ITEMS = re.compile(
    r"\b(callers_admit|resume_held|run_again|commit_at|plan_of|hand_over_step|tick_with|run_steps|CoreCommit"
    r"|CoreJob|CoreMove|CORE_JOBS|JournalFacts|MAX_NESTED|accept_on_own_proof|JOB_INVITATION_END|people_jobs)\b"
    r"|\bcall\s*::\s*(run|invitee|measurement|nested|waiting)\b|\btick\s*::\s*(land|due)\b"
    r"|\bFrozen(Actor|Origin)\s*::\s*(freeze|thaw)\b"
    r"|\b\w*gate\w*\s*\.\s*(store|keystore|folded|tables|verbs|machine|copy|signing_key|nested)\b(?!\s*\()"
    r"|\.\s*signing_key\b(?!\s*\()")
# Opened items whose words packs also use for their own (pack-mail's `read_outside`, pack-lens's `read_state`; the
# packs' tests' own `vault_place`, so that one by its path): found in a file that names `core_gate` (a glob `use` included).
OPENED_COMMON_NAMES = re.compile(r"\b(read_outside|read_state|find_call|run_home|run_here|this_copy)\b|\bopen\s*::\s*vault_place\b"
                                 r"|\bworker\s*\(|\.\s*thaw\s*\(")
NAMES_THE_GATE = re.compile(r"\bcore_gate\b")
# The Gate's fields under a receiver whose name does not say gate: `(*gate).machine`, `vault.gate().folded`, and a
# name bound to a gate-named value in the same file (`let g = &mut gate; g.folded = ..`).
GATE_FIELDS = r"(store|keystore|folded|tables|verbs|machine|copy|signing_key|nested)\b(?!\s*\()"
GATE_FIELD_OTHER_RECEIVER = re.compile(r"\(\s*\*\s*\w*gate\w*\s*\)\s*\.\s*" + GATE_FIELDS + r"|\bgate\s*\(\s*\)\s*\.\s*" + GATE_FIELDS)
GATE_ALIAS = re.compile(r"\blet\s+(?:mut\s+)?(\w+)\s*(?::[^=;]*)?=\s*&?\s*(?:mut\s+)?\*?\s*[\w.]*gate\w*\s*(?:\(\s*\))?\s*;")
# A `use core_gate::..` tree, read path by path (braces opened, aliases cut): a path to an opened module or item, and
# a glob of a module that holds one, are found however the tree brings them in.
USE_OF_THE_GATE = re.compile(r"\buse\s+core_gate\s*::\s*([^;]*);")
OPENED_PATHS = ("call::run", "call::invitee", "call::measurement", "call::nested", "call::waiting", "tick::land", "tick::due",
                "tick::people_jobs", "open::vault_place")
OPENED_GLOB_MODULES = frozenset({"call", "tick", "open", "effect", "commit", "core_body::part_b::replica", "tick::due"})


def use_paths(tree: str, prefix: str = "") -> list[str]:
    """The paths a `use` tree names, braces opened and `as` cut: `call::{run, x::Y as Z}` -> call::run, call::x::Y."""
    tree = re.sub(r"\s+", " ", tree).strip()
    if "{" not in tree:
        path = (prefix + tree.split(" as ")[0]).replace(" ", "")
        return [path] if tree else []
    head, body = tree[:tree.index("{")].replace(" ", ""), tree[tree.index("{") + 1:tree.rindex("}")]
    parts, depth, part = [], 0, ""
    for ch in body:
        if ch == "," and depth == 0:
            parts.append(part)
            part = ""
            continue
        depth += (ch == "{") - (ch == "}")
        part += ch
    parts.append(part)
    paths = []
    for p in (x.strip() for x in parts):
        if p == "self" or p.startswith("self "):
            paths.append((prefix + head).rstrip(":"))
        elif p:
            paths += use_paths(p, prefix + head)
    return paths


def opened_in_uses(code: str) -> list[tuple[int, str]]:
    """(j) The `use core_gate::..` trees that bring in an opened module or item by a brace or an alias, or a glob of a
    module that holds one."""
    hits = []
    for m in USE_OF_THE_GATE.finditer(code):
        for path in use_paths(m.group(1)):
            if path.endswith("::*") and path[:-3] in OPENED_GLOB_MODULES:
                hits.append((m.start(), f"a glob of `core_gate::{path[:-3]}`, which holds items opened by core-gate for core-gate-tests alone"))
            elif any(path == o or path.startswith(o + "::") for o in OPENED_PATHS):
                hits.append((m.start(), f"brings in `core_gate::{path}`, opened by core-gate for core-gate-tests alone"))
    return hits

# (c) The deny list: crate names (shell patterns) read against every package of Cargo.lock.
DENIED_CRATES: dict[str, list[str]] = {
    "network client": [
        "reqwest", "hyper", "hyper-*", "h2", "h3", "h3-*", "ureq", "curl", "curl-sys", "isahc", "surf",
        "attohttpc", "minreq", "http-req", "awc", "actix-web", "actix-http", "tonic", "quinn", "quinn-*",
        "tungstenite", "tokio-tungstenite", "async-tungstenite", "websocket", "native-tls", "rustls",
        "tokio-rustls", "openssl", "openssl-sys", "lettre", "trust-dns-*", "hickory-*", "socket2",
        "libp2p", "libp2p-*", "zmq", "nats", "async-nats", "rumqttc", "paho-mqtt",
    ],
    "async runtime": [
        "tokio", "tokio-util", "tokio-uring", "async-std", "smol", "async-executor",
        "async-global-executor", "glommio", "monoio", "actix-rt", "futures-executor", "embassy-executor",
        "bastion", "mio",
    ],
    "payment or cloud billing client": [
        "stripe", "async-stripe", "stripe-*", "*-stripe", "paypal*", "braintree*", "adyen*", "square*",
        "coinbase*", "ethers", "ethers-*", "web3", "alloy-provider", "aws-sdk-*", "aws-config",
        "google-cloud-*", "azure_*",
    ],
}

# (c) The folders whose members may reach a network client by a normal or build dependency: the host, which is
# the one place a request leaves through, and the test equipment that answers it on this machine's loopback.
NETWORK_ALLOWED_AREAS = ("hosts", "proofs")

# (c) Crates that reach the disk when they are a normal dependency of a core or pack crate.
DISK_CRATES = [
    "tempfile", "heed", "heed-*", "lmdb", "lmdb-*", "rusqlite", "sqlite", "sled", "redb", "rocksdb",
    "fs-err", "fs2", "fs4", "fd-lock", "memmap", "memmap2", "walkdir", "notify", "dirs", "dirs-*",
    "directories", "fslock", "file-lock",
]
# (h) Crates of a clock or of random numbers, as a normal dependency.
CLOCK_CRATES = ["chrono", "time", "jiff", "humantime"]
RANDOM_CRATES = ["getrandom", "rand", "rand_core", "rand_chacha", "fastrand", "oorandom"]

DISK_ALLOWED = {"core-store", "core-secret"}
# (a) The files outside the Store that may hold the write handle and open a store: (crate, path in it).
# ARCHITECTURE-GATE.md rule 1: only the commit door names `WriteHandle`. If the Gate's `open` must call
# `Store::open` itself, add ("core-gate", "src/open.rs") here; the lint then stops listing it.
# The Gate owns the only write handle: lib.rs holds the Writer value, open.rs opens the Store, commit.rs writes.
STORE_ACCESS_ALLOWED_FILES = [("core-gate", "src/commit.rs"), ("core-gate", "src/lib.rs"), ("core-gate", "src/open.rs")]
RANDOM_ALLOWED = {"core-secret"}

STORE_ACCESS = [
    (re.compile(r"\bWriteHandle\b"), "names WriteHandle"),
    (re.compile(r"\bStore\s*::\s*open\w*"), "calls Store::open*"),
    (re.compile(r"(?<!::)\bopen_in_memory\b"), "names open_in_memory"),
    (re.compile(r"(?<!::)\bopen_lmdb\b"), "names open_lmdb"),
    (re.compile(r"\bapply_proved\s*\("), "calls apply_proved("),
]
APPLY_CALL = re.compile(r"(\w+)\s*\)?\s*\.\s*apply\s*\(\s*(\w*)")
COMMIT_PROOF_IMPL = re.compile(
    r"\bimpl\b(?:\s*<[^{;]*?>)?\s*(?:::)?(?:\w+\s*::\s*)*CommitProof\s*(?:<[^{;]*?>)?\s+for\b")
NETWORK_IN_CODE = re.compile(r"\bstd\s*::\s*net\b|\bTcpStream\b|\bUdpSocket\b|\bTcpListener\b")
DISK_IN_CODE = re.compile(
    r"\bstd\s*::\s*fs\b|(?<!\w)(?<!::)fs\s*::\s*\w|\bFile\s*::|\bOpenOptions\b|\bDirBuilder\b"
    r"|\btempfile\s*::|\bmemmap2?\s*::")
UNSAFE = re.compile(r"\bunsafe\b")
ALLOW_UNSAFE = re.compile(r"#\s*(!?)\s*\[\s*allow\s*\([^\]]*\bunsafe_code\b[^\]]*\)\s*\]")
FORBIDDEN_MACROS = re.compile(r"\b(todo|unimplemented|dbg)!\s*[(\[{]")
BANNED_WORD = re.compile("con" + "sent", re.IGNORECASE)
# (f) The one named exception (card COMPLIANCE-SEED-WORD, the chief's ruling of 5 Dec 2026). The compliance pack's seed
# rows quote the statutes that govern outreach (UK PECR reg 22, ePrivacy directive art. 13, UWG §7, CAN-SPAM, ...); a
# statute's own word for the lawful basis is kept as the statute writes it, so the outreach verdicts keep their source.
# The exception is that file and that field alone: a line holding only the `requirement` field of an entry of `rows`.
# W0-6 removes this exception alongside packs/pack-compliance/.
QUOTED_LAW_FILE = "packs/pack-compliance/seed_v1.json"
QUOTED_LAW_FIELD = "requirement"
QUOTED_LAW_LINE = re.compile(r'^\s*"' + QUOTED_LAW_FIELD + r'"\s*:\s*(".*")\s*,?\s*$')
DERIVE = re.compile(r"#\s*\[\s*derive\s*\(([^\]]*)\)\s*\]")
SERIALIZE_IMPL = re.compile(r"\bimpl\b[^{;]*?\bSerialize\s+for\b")
HASH_COLLECTION = re.compile(r"\bHash(Map|Set)\b")
CLOCK_IN_CODE = re.compile(
    r"\bSystemTime\s*::\s*now\b|\bInstant\s*::\s*now\b|\bUtc\s*::\s*now\b|\bLocal\s*::\s*now\b"
    r"|\bOffsetDateTime\s*::\s*now")
RANDOM_IN_CODE = re.compile(r"\bgetrandom\b|\brand\s*::|\brand_core\s*::|\bOsRng\b|\bthread_rng\b|\bfastrand\b")
STARTS_IN_CODE = re.compile(r"\bthread\s*::\s*(spawn|Builder|scope)\b|\bCommand\s*::\s*new\b")


@dataclass
class Finding:
    rule: str
    level: str      # "HARD", "soft" or "info"
    file: str
    line: int
    crate: str
    what: str
    text: str


class Linter:
    def __init__(self, workspace: Workspace):
        self.ws = workspace
        self.findings: list[Finding] = []
        self.files = workspace.rust_files()
        store = workspace.member("core-store")
        self.store_folder = store.folder if store else workspace.root / "core" / "core-store"
        self.store_access_files = set()
        for crate, inside in STORE_ACCESS_ALLOWED_FILES:
            member = workspace.member(crate)
            if member:
                self.store_access_files.add((member.folder / inside).resolve())
        self.disk_lines: dict[str, int] = {}

    # -- helpers ------------------------------------------------------------------------------
    def add(self, rule: str, level: str, f: RustFile | None, line: int, what: str, crate: str = "",
            file: str = "", text: str = "") -> None:
        if f is not None:
            file = f.relative
            crate = crate or (f.member.name if f.member else "")
            lines = f.text.split("\n")
            text = text or (lines[line - 1].strip() if 0 < line <= len(lines) else "")
        if level == "HARD" and rule not in HARD_RULES:
            level = "soft"
        self.findings.append(Finding(rule, level, file, line, crate, what, text[:110]))

    def area(self, f: RustFile) -> str:
        rel = f.relative
        top = rel.split("/", 1)[0]
        return top

    def is_core_or_pack(self, f: RustFile) -> bool:
        return f.member is not None and (f.member.is_core or f.member.is_pack or self.area(f) == "packs")

    def shipped_matches(self, f: RustFile, pattern: re.Pattern, text: str | None = None):
        source = f.code if text is None else text
        flags = f.test_lines()
        for m in pattern.finditer(source):
            line = f.line_of(m.start())
            if not flags[line]:
                yield m, line

    # -- the rules ----------------------------------------------------------------------------
    def rule_a(self) -> None:
        for f in self.files:
            if not self.is_core_or_pack(f) or self.area(f) in ("proofs", "hosts"):
                continue
            if f.path in self.store_access_files or self.store_folder in f.path.parents:
                continue
            for pattern, what in STORE_ACCESS:
                for m, line in self.shipped_matches(f, pattern):
                    self.add("a", "HARD", f, line, what)
            for m, line in self.shipped_matches(f, APPLY_CALL):
                receiver, argument = m.group(1), m.group(2)
                if re.search(r"(?i)write|handle", receiver) or argument in ("Change", "change"):
                    self.add("a", "HARD", f, line, f"calls .apply( on `{receiver}` (a write handle by its name)")

    def rule_b(self) -> None:
        for f in self.files:
            for m in COMMIT_PROOF_IMPL.finditer(f.code):
                line = f.line_of(m.start())
                if self.store_folder in f.path.parents:
                    continue
                if f.test_lines()[line]:
                    self.add("b", "info", f, line, "impl CommitProof in test code (no fault)")
                else:
                    self.add("b", "HARD", f, line, "impl CommitProof outside the Store")

    def lock_packages(self) -> tuple[dict[str, set[str]], dict[str, list[str]]]:
        """(versions of each package, the names each package depends on) from Cargo.lock."""
        lock = self.ws.root / "Cargo.lock"
        versions: dict[str, set[str]] = {}
        edges: dict[str, list[str]] = {}
        if not lock.is_file():
            self.add("c", "info", None, 0, "no Cargo.lock: the crate graph was not checked", file="Cargo.lock")
            return versions, edges
        data = tomllib.loads(lock.read_text(encoding="utf-8"))
        for package in data.get("package", []):
            versions.setdefault(package["name"], set()).add(package.get("version", "?"))
            edges.setdefault(package["name"], [])
            for dep in package.get("dependencies", []):
                edges[package["name"]].append(dep.split(" ")[0])
        return versions, edges

    def rule_c(self) -> None:
        versions, edges = self.lock_packages()
        member_names = [m.name for m in self.ws.members]
        for name in sorted(versions):
            for kind, patterns in DENIED_CRATES.items():
                if not fnmatch_any(name, patterns):
                    continue
                path = self.path_to(name, member_names, edges)
                if kind == "network client":
                    reaching, beyond = self.network_reach(name, edges)
                    if reaching and not beyond:
                        self.add("c", "info", None, 0, f"{kind} in the host alone: {name} {', '.join(sorted(versions[name]))}",
                                 file="Cargo.lock", crate=reaching[0], text="reached by " + ", ".join(reaching))
                        continue
                    if beyond:
                        path = beyond
                via = " -> ".join(path) if path else "no workspace member reaches it"
                self.add("c", "HARD", None, 0, f"{kind} in the crate graph: {name} {', '.join(sorted(versions[name]))}",
                         file="Cargo.lock", crate=path[0] if path else "", text=via)
        for f in self.files:
            if not self.is_core_or_pack(f):
                continue
            for m, line in self.shipped_matches(f, NETWORK_IN_CODE):
                self.add("c", "HARD", f, line, "network in code (std::net)")
            for m, line in self.shipped_matches(f, DISK_IN_CODE):
                crate = f.member.name if f.member else ""
                self.disk_lines[crate] = self.disk_lines.get(crate, 0) + 1
                if crate not in DISK_ALLOWED:
                    self.add("c", "HARD", f, line, "touches the disk; only Store and Secret may")
        for member in self.ws.members:
            if not (member.is_core or member.is_pack):
                continue
            for dep in member.dependencies:
                if dep.kind in ("normal", "build") and fnmatch_any(dep.package, DISK_CRATES) \
                        and member.name not in DISK_ALLOWED:
                    self.add("c", "HARD", None, 0, f"a disk crate as a {dep.kind} dependency: {dep.package}",
                             file=self.ws.relative(member.manifest), crate=member.name)
        for crate, count in sorted(self.disk_lines.items()):
            self.add("c", "info", None, 0, f"touches the disk in {count} line(s) of shipped code",
                     file="-", crate=crate)

    def network_reach(self, target: str, edges: dict[str, list[str]]) -> tuple[list[str], list[str]]:
        """(the members that reach `target` by normal and build dependencies; the path of the first member
        outside hosts/ and proofs/ that does so, or that names `target` in its manifest in any kind).
        A member's dev-dependencies are not followed: a pack's tests may stand on the host."""
        shipped = {m.name: [d.package for d in m.dependencies if d.kind in ("normal", "build")] for m in self.ws.members}
        graph = {**edges, **shipped}
        reaching, beyond = [], []
        for member in self.ws.members:
            path = self.path_to(target, [member.name], graph)
            if path:
                reaching.append(member.name)
            elif any(d.package == target for d in member.dependencies):
                path = [member.name, target]
            if path and not beyond and self.ws.relative(member.manifest).split("/", 1)[0] not in NETWORK_ALLOWED_AREAS:
                beyond = path
        return reaching, beyond

    @staticmethod
    def path_to(target: str, starts: list[str], edges: dict[str, list[str]]) -> list[str]:
        for start in starts:
            seen = {start: None}
            queue = deque([start])
            while queue:
                node = queue.popleft()
                if node == target:
                    path = [node]
                    while seen[path[-1]] is not None:
                        path.append(seen[path[-1]])
                    return list(reversed(path))
                for nxt in edges.get(node, []):
                    if nxt not in seen:
                        seen[nxt] = node
                        queue.append(nxt)
        return []

    def rule_d(self) -> None:
        for f in self.files:
            allowed: list[tuple[int, int, bool]] = []
            original = f.text.split("\n")
            without_comments = f.code_with_strings.split("\n")
            for m in ALLOW_UNSAFE.finditer(f.code):
                line = f.line_of(m.start())
                if m.group(1) == "!":
                    self.add("d", "soft", f, line, "#![allow(unsafe_code)] for a whole module or crate")
                    continue
                end = item_end(f.code, m.end())
                window = range(max(1, line - 3), line + 1)
                reason = any(original[k - 1].strip() != without_comments[k - 1].strip() for k in window)
                allowed.append((m.start(), end, reason))
            for m in UNSAFE.finditer(f.code):
                line = f.line_of(m.start())
                around = [a for a in allowed if a[0] <= m.start() < a[1]]
                safety = any("SAFETY" in original[k - 1] for k in range(max(1, line - 6), line + 1))
                if not around:
                    self.add("d", "soft", f, line, "unsafe outside any #[allow(unsafe_code)]")
                elif not (any(a[2] for a in around) or safety):
                    self.add("d", "soft", f, line, "unsafe under #[allow(unsafe_code)] with no reason")

    def rule_e(self) -> None:
        for f in self.files:
            for m in FORBIDDEN_MACROS.finditer(f.code):
                self.add("e", "HARD", f, f.line_of(m.start()), f"{m.group(1)}! in code")

    def rule_f(self) -> None:
        # The copied leaves (leaves/) keep the old engine's text and name outside interfaces by their own names
        # (a platform's API): they are not scanned for the word.
        tops = [self.ws.root / name for name in ("core", "packs", "proofs", "hosts", "import", "tools")]
        leaves = (self.ws.root / "leaves").resolve()
        paths = []
        for top in tops:
            paths += list(self.ws.walk(top))
        paths += [p for p in self.ws.walk(self.ws.root, (".md",))]
        for path in dict.fromkeys(p.resolve() for p in paths):
            if leaves in path.parents:
                continue
            try:
                raw = path.read_bytes()
            except OSError:
                continue
            if b"\0" in raw[:8192]:
                continue
            text = raw.decode("utf-8", errors="replace")
            relative = self.ws.relative(path)
            lines = text.split("\n")
            for number, level in banned_word_lines(relative, text):
                member = self.ws.member_of(path)
                what = "the banned word" if level == "HARD" else "the word in quoted law (card COMPLIANCE-SEED-WORD)"
                self.add("f", level, None, number, what, file=relative, crate=member.name if member else "",
                         text=lines[number - 1].strip())

    def rule_g(self) -> None:
        for f in self.files:
            if not self.is_core_or_pack(f):
                continue
            flags = f.test_lines()
            for m in DERIVE.finditer(f.code):
                if not re.search(r"\bSerialize\b", m.group(1)) or flags[f.line_of(m.start())]:
                    continue
                end = item_end(f.code, m.end())
                for h in HASH_COLLECTION.finditer(f.code, m.end(), end):
                    self.add("g", "soft", f, f.line_of(h.start()), f"Hash{h.group(1)} in a type that derives Serialize")
            for m in SERIALIZE_IMPL.finditer(f.code):
                if flags[f.line_of(m.start())]:
                    continue
                brace = f.code.find("{", m.end())
                if brace == -1:
                    continue
                end = matching_close(f.code, brace)
                for h in HASH_COLLECTION.finditer(f.code, brace, end):
                    self.add("g", "soft", f, f.line_of(h.start()), f"Hash{h.group(1)} in an impl Serialize")

    def rule_h(self) -> None:
        for f in self.files:
            if not self.is_core_or_pack(f):
                continue
            crate = f.member.name if f.member else ""
            for m, line in self.shipped_matches(f, CLOCK_IN_CODE):
                self.add("h", "soft", f, line, "reads a clock")
            if crate not in RANDOM_ALLOWED:
                for m, line in self.shipped_matches(f, RANDOM_IN_CODE):
                    self.add("h", "soft", f, line, "reads random numbers")
        for member in self.ws.members:
            if not (member.is_core or member.is_pack):
                continue
            for dep in member.dependencies:
                if dep.kind != "normal":
                    continue
                if fnmatch_any(dep.package, CLOCK_CRATES):
                    self.add("h", "soft", None, 0, f"a clock crate as a normal dependency: {dep.package}",
                             file=self.ws.relative(member.manifest), crate=member.name)
                if fnmatch_any(dep.package, RANDOM_CRATES) and member.name not in RANDOM_ALLOWED:
                    self.add("h", "soft", None, 0, f"a random-number crate as a normal dependency: {dep.package}",
                             file=self.ws.relative(member.manifest), crate=member.name)

    def rule_i(self) -> None:
        for f in self.files:
            if not self.is_core_or_pack(f) or (f.member and f.member.name == "core-gate"):
                continue
            for m, line in self.shipped_matches(f, STARTS_IN_CODE):
                self.add("i", "soft", f, line, "starts a thread or a process")

    def rule_j(self) -> None:
        self_path = Path(__file__).resolve()
        for manifest in [self.ws.root / "Cargo.toml"] + [m.manifest for m in self.ws.members if m.name not in OPENED_ALLOWED]:
            for number, what in opened_in_manifest(manifest.read_text(encoding="utf-8", errors="replace")):
                self.add("j", "HARD", None, number, what, file=self.ws.relative(manifest),
                         crate=self.ws.member_of(manifest).name if self.ws.member_of(manifest) else "")
        for path in self.ws.walk(self.ws.root / "tools"):
            if path.resolve() == self_path or path.suffix == ".rs":
                continue
            text = path.read_text(encoding="utf-8", errors="replace")
            for number, line in enumerate(text.split("\n"), start=1):
                if OPENED_FEATURE_NAME.search(line):
                    self.add("j", "HARD", None, number, f"turns on {OPENED_FEATURE} outside core-gate-tests",
                             file=self.ws.relative(path), text=line.strip())
        for f in self.files:
            if f.member is None or f.member.name in OPENED_ALLOWED:
                continue
            reaches_gate = any(d.package == "core-gate" for d in f.member.dependencies)
            for start, what in opened_in_code(f.code, f.code_with_strings, reaches_gate):
                self.add("j", "HARD", f, f.line_of(start), what)

    def test_file_shipping(self) -> None:
        for f in self.files:
            if f.declared_without_cfg_test and f.test_file_reason == "named tests*.rs":
                self.add("a", "info", f, 1,
                         f"named tests*.rs but compiled into the crate by a plain mod at {f.declared_without_cfg_test}; "
                         "the scan treats it as test code")

    def run(self) -> list[Finding]:
        for rule in (self.rule_a, self.rule_b, self.rule_c, self.rule_d, self.rule_e, self.rule_f,
                     self.rule_g, self.rule_h, self.rule_i, self.rule_j, self.test_file_shipping):
            rule()
        order = {"HARD": 0, "soft": 1, "info": 2}
        self.findings.sort(key=lambda x: (x.rule, order[x.level], x.file, x.line))
        return self.findings


def quoted_law_lines(text: str) -> set[int]:
    """(f) The lines of QUOTED_LAW_FILE that hold nothing but a seed row's `requirement`: the key and one JSON string
    that is the `requirement` of an entry of `rows`. A text that is not a JSON object with rows has none."""
    try:
        rows = json.loads(text).get("rows", [])
        quotes = {r[QUOTED_LAW_FIELD] for r in rows if isinstance(r, dict) and isinstance(r.get(QUOTED_LAW_FIELD), str)}
    except (ValueError, AttributeError, TypeError):
        return set()
    found = set()
    for number, line in enumerate(text.split("\n"), start=1):
        m = QUOTED_LAW_LINE.match(line)
        try:
            if m and json.loads(m.group(1)) in quotes:
                found.add(number)
        except ValueError:  # a second pair on the line: not the field alone
            continue
    return found


def banned_word_lines(relative: str, text: str) -> list[tuple[int, str]]:
    """(f) The lines of a file (by its path from the workspace root) that hold the banned word, each with its level:
    info for quoted law under the one named exception, HARD everywhere else."""
    quoted = quoted_law_lines(text) if relative == QUOTED_LAW_FILE else set()
    return [(number, "info" if number in quoted else "HARD")
            for number, line in enumerate(text.split("\n"), start=1) if BANNED_WORD.search(line)]


def opened_in_manifest(text: str) -> list[tuple[int, str]]:
    """(j) The lines of a manifest that turn on core-gate's OPENED_FEATURE (comments cut)."""
    return [(number, f"turns on {OPENED_FEATURE} outside core-gate-tests")
            for number, line in enumerate(text.split("\n"), start=1) if OPENED_FEATURE_NAME.search(line.split("#", 1)[0])]


def opened_in_code(code: str, code_with_strings: str, reaches_gate: bool) -> list[tuple[int, str]]:
    """(j) Where a Rust file of a member other than core-gate and core-gate-tests names the feature (in a `cfg`, so
    strings are kept) or, when the member depends on core-gate, one of the items or fields it opens."""
    hits = [(m.start(), f"names {OPENED_FEATURE} outside core-gate-tests") for m in OPENED_FEATURE_NAME.finditer(code_with_strings)]
    if reaches_gate:
        hits += [(m.start(), f"names `{m.group(0)}`, opened by core-gate for core-gate-tests alone")
                 for m in OPENED_ITEMS.finditer(code)]
        hits += [(m.start(), f"names `{m.group(0)}`, a field core-gate opens for core-gate-tests alone")
                 for m in GATE_FIELD_OTHER_RECEIVER.finditer(code)]
        for alias in {m.group(1) for m in GATE_ALIAS.finditer(code)}:
            hits += [(m.start(), f"names `{m.group(0)}` through `{alias}`, bound to the Gate: a field opened for core-gate-tests alone")
                     for m in re.finditer(r"\b" + re.escape(alias) + r"\s*\.\s*" + GATE_FIELDS, code)]
        if NAMES_THE_GATE.search(code):
            hits += [(m.start(), f"names `{m.group(0)}` in a file that names core_gate (opened for core-gate-tests alone)")
                     for m in OPENED_COMMON_NAMES.finditer(code)]
        # A tree whose statement another hit names already is told once.
        hits += [(start, what) for start, what in opened_in_uses(code) if not any(start <= h < code.find(";", start) for h, _ in hits)]
    return sorted(hits)


def self_test() -> int:
    """Rule (j) over fixed lines: a host's or a pack's test that reaches an opened step, field or the feature is
    found; the Gate's four entries, a comment and a member that does not depend on core-gate are not."""
    cases = [  # what, the text, a manifest (True) or Rust code, reaches core-gate, hits expected
        ("the core's own commit by its path", "core_gate::tick::land(&mut gate, commit, times);", False, True, 1),
        ("a step brought in by a glob", "use core_gate::tick::*;\nlet r = tick_with(&mut gate, t, b, &[]);", False, True, 2),
        ("call::run brought in by a brace", "use core_gate::call::{run, Origin};\nrun(&mut gate, req, Origin::Host, t);", False, True, 1),
        ("the core's own commit by a brace and an alias", "use core_gate::tick::{land as l, TickBudget};\nl(&mut gate, c, t);", False, True, 1),
        ("a glob of call, and run", "use core_gate::call::*;\nrun(&mut gate, req, o, t);", False, True, 1),
        ("the module due by a brace", "use core_gate::tick::{due};", False, True, 1),
        ("vault_place by a brace", "use core_gate::open::{vault_place};\nlet p = vault_place();", False, True, 1),
        ("a held act's actor thawed", "let actor = core_gate::call::read_held(&v, &h).unwrap().0.actor.thaw();", False, True, 1),
        ("the worker of the tick", "use core_gate::tick::TickBudget;\nlet w = worker(&gate);", False, True, 1),
        ("a field under a name bound to the Gate", "let g = &mut gate;\ng.folded = other;", False, True, 1),
        ("a field through the vault's gate()", "let f = vault.gate().folded.clone();", False, True, 1),
        ("a field through a dereference", "(*gate).machine = id;", False, True, 1),
        ("a host's own entries by a brace", "use core_gate::{Gate, types::CallAnswer};\nlet a = gate.call(r, t);", False, True, 0),
        ("call::run through an alias of the crate", "use core_gate as g;\ng::call::run(&mut gate, req, origin, t);", False, True, 1),
        ("the commit door and its plan", "let plan = plan_of(id, verb, actor, o, end, batch); commit_at(&mut gate, plan, t);", False, True, 2),
        ("the judged state assigned", "gate.folded = other;\nself.gate_b.machine = id;", False, True, 2),
        ("the signing key read under another receiver", "let k = host.signing_key.clone();", False, True, 1),
        ("a common word of an opened item, in a file that names the Gate", "use core_gate::effect::*;\nread_outside(&mut gate, h, None, c, 0, b, false, t);", False, True, 2),
        ("a pack's own items of the same words", "fn vault_place() -> Place { p }\nif kept.folded { read_state(s, k); }", False, True, 0),
        ("the feature in a test's cfg", '#[cfg(feature = "opened_for_its_tests")]\nfn t() {}', False, True, 1),
        ("the feature in a host's manifest", 'core-gate = { workspace = true, features = ["opened_for_its_tests"] }', True, True, 1),
        ("the Gate's entries", "let a = gate.call(req, t); gate.tick(t); Gate::open(dir, t);", False, True, 0),
        ("a comment that names a step", "// tick::land and commit_at are the Gate's own\nlet x = 1;", False, True, 0),
        ("a member that does not depend on core-gate", "fn commit_at() {}\nlet r = read_state(v);", False, False, 0),
        ("a manifest line in a comment", '# opened_for_its_tests is core-gate-tests\'s alone', True, True, 0),
    ]
    held = []
    for what, text, manifest, reaches, expected in cases:
        found = len(opened_in_manifest(text)) if manifest else len(opened_in_code(mask_rust(text), mask_rust(text, keep_strings=True), reaches))
        held.append(found == expected)
        print(f"  {'holds' if found == expected else 'FAILS'}  {what}: {found} found, {expected} expected")
    # (f) The quoted law of the compliance seed is let through; the word anywhere else stays HARD.
    word = "Con" + "sent"
    quote = f"Reg 22: prior {word.lower()} of an individual subscriber."
    seed = json.dumps({"warning": "seed", "rows": [{"rule_kind": "lawful_basis", QUOTED_LAW_FIELD: quote,
                                                    "penalty_note": "none"}]}, indent=2)
    word_cases = [  # what, the file's path, its text, HARD lines expected, info lines expected
        ("a statute quoted in a seed row's requirement", QUOTED_LAW_FILE, seed, 0, 1),
        ("the word in another field of the seed", QUOTED_LAW_FILE, seed.replace('"none"', f'"{word} given"'), 1, 1),
        ("the word as a key of the seed", QUOTED_LAW_FILE, seed.replace('"rule_kind"', f'"{word.lower()}_kind"'), 1, 1),
        ("a second pair on the requirement's line", QUOTED_LAW_FILE,
         seed.replace(f'"{quote}",', f'"{quote}", "verdict": "{word}",'), 1, 0),
        ("a requirement outside the rows", QUOTED_LAW_FILE, json.dumps({QUOTED_LAW_FIELD: quote}, indent=2), 1, 0),
        ("the seed when it is not JSON", QUOTED_LAW_FILE, seed + "\n}", 1, 0),
        ("the same quote in another pack's seed", "packs/pack-mail/seed_v1.json", seed, 1, 0),
        ("the same file name under another pack", "packs/pack-compliance-copy/seed_v1.json", seed, 1, 0),
        ("the word in the compliance pack's code", "packs/pack-compliance/src/lib.rs", f"// {word} rows\nfn f() {{}}", 1, 0),
        ("the word in a note", "packs/pack-compliance/NOTES.md", f"Asks for {word.lower()}.", 1, 0),
    ]
    for what, relative, text, hard, info in word_cases:
        levels = [level for _, level in banned_word_lines(relative, text)]
        found = (levels.count("HARD"), levels.count("info"))
        held.append(found == (hard, info))
        print(f"  {'holds' if found == (hard, info) else 'FAILS'}  (f) {what}: {found[0]} HARD and {found[1]} info found, "
              f"{hard} and {info} expected")
    print(f"self-test: {sum(held)} of {len(held)} hold")
    return 0 if all(held) else 1


def print_table(workspace: Workspace, findings: list[Finding]) -> None:
    print(f"Boundary lint of {workspace.root}")
    print(f"{len(workspace.members)} members, {len(workspace.rust_files())} Rust files scanned")
    print()
    print("Summary by rule:")
    for rule, title in RULE_TITLES.items():
        mine = [x for x in findings if x.rule == rule]
        hard = sum(1 for x in mine if x.level == "HARD")
        soft = sum(1 for x in mine if x.level == "soft")
        info = sum(1 for x in mine if x.level == "info")
        state = "BROKEN" if hard else ("findings" if soft else "ok")
        kind = "hard" if rule in HARD_RULES else "soft"
        print(f"  ({rule}) {kind:<4} {state:<8} hard {hard:>3}  soft {soft:>3}  info {info:>3}  {title}")
    print()
    if not findings:
        print("No findings.")
        return
    rows = [("rule", "level", "where", "crate", "finding", "line text")]
    for x in findings:
        where = f"{x.file}:{x.line}" if x.line else x.file
        rows.append((f"({x.rule})", x.level, where, x.crate or "-", x.what, x.text))
    widths = [min(60, max(len(r[k]) for r in rows)) for k in range(5)]
    for k, r in enumerate(rows):
        cells = [r[i].ljust(widths[i]) for i in range(5)] + [r[5]]
        print("  ".join(cells).rstrip())
        if k == 0:
            print("-" * (sum(widths) + 10 + 20))
    print()
    print("A text scan: the limits are in this script's header (python3 -I tools/lint_boundaries.py --help).")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--workspace", type=Path, default=default_workspace_root(__file__))
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        return self_test()
    try:
        workspace = Workspace(args.workspace)
    except SystemExit as error:
        print(error, file=sys.stderr)
        return 2
    findings = Linter(workspace).run()
    broken = sorted({x.rule for x in findings if x.level == "HARD"})
    if args.json:
        json.dump({"workspace": str(workspace.root), "broken_hard_rules": broken,
                   "rules": RULE_TITLES, "hard_rules": sorted(HARD_RULES),
                   "findings": [asdict(x) for x in findings]}, sys.stdout, indent=2)
        print()
    else:
        print_table(workspace, findings)
    return 1 if broken else 0


if __name__ == "__main__":
    signal.signal(signal.SIGPIPE, signal.SIG_DFL)
    sys.exit(main())

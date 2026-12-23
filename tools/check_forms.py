#!/usr/bin/env python3
"""Check that a published form is written once: no pack spells again a type, or a kind's name, that a crate of
published forms holds.

What it does
  A crate of published forms (`packs/forms-*`, layer `forms`) holds the values one pack publishes to others, and the
  names of that pack's kinds. Every other crate that sends, reads or hears them names that crate. This check finds, in the
  code of every pack that ships (no test), a type with `Serialize` or `Deserialize` derived that is one of them again:
  (same)     the same members in the same order: under the same name; or, in a pack that does not publish it, under
             another name, when it has three members or more (five, for an enum whose cases hold nothing);
  (drifted)  the same name, and one list of members is the beginning of the other: two members at least are shared.
             The bytes of a form carry places and no names, so such a copy reads a new value wrongly or not at all.
  It also finds (spelled) `Name::new("<name>")` of a name such a crate holds, in the publisher's own code too.
  Members are compared with the types inside them, across files and crates, so a copy that also renames what it holds
  is found. A type that is a pack's own and only looks the same says so in the comment above it: `OWN FORM: <why>`.

Arguments
  --workspace PATH   the workspace root (default: the folder above this tools folder)
  --packs A,B,...    these packs must hold no copy; without it every pack is counted and none is a fault

Exit codes
  0  no copy in the packs named (or none were named)    1  a copy in a pack named    2  the workspace cannot be read

Limits
  A text scan, not the compiler's view: a type made by a macro, a tuple in place of a form, and a form taken apart by
  hand are not seen; nor is a small type under another name, or a kind's name that is a plain string.
"""
import argparse, bisect, hashlib, os, re, sys
from dataclasses import dataclass, field
from pathlib import Path
sys.path.insert(0, str(Path(os.path.abspath(__file__)).parent))
import rust_workspace as rw

_TYPE = re.compile(r"^[ \t]*(pub(?:\([^)]*\))?[ \t]+)?(struct|enum)[ \t]+([A-Z]\w*)\s*([{(])", re.M)
_DERIVE = re.compile(r"\bderive\s*\(([^)]*)\)")
_NAME = re.compile(r'\bName::new\(\s*"([^"\n]+)"')


# What the scan must not read as code: comments, strings, characters.
_NOT_CODE = re.compile(r"""//[^\n]*|/\*.*?\*/|\bb?r(#*)".*?"\1|"(?:[^"\\]|\\.)*"|'(?:[^'\\\n]|\\[^\n]{1,10}?)'""", re.S)


@dataclass
class Source:
    """One file of a crate's `src`, with its comments and literals blanked in `code`."""
    crate: str
    relative: str
    text: str
    code: str = ""
    spans: list = field(default_factory=list)
    line_starts: list = field(default_factory=list)

    def __post_init__(self):
        self.code = _NOT_CODE.sub(lambda m: re.sub(r"[^\n]", " ", m.group(0)), self.text)
        self.line_starts = [0] + [m.end() for m in re.finditer("\n", self.text)]
        self.whole, self.spans = rw.test_spans(self.code)
        # The names it takes from crates of published forms: as the file says them -> (the crate, the name there).
        self.named = {}
        for crate, taken in re.findall(r"\buse\s+(forms_\w+)::([^;]*);", self.code):
            for name, said in re.findall(r"(\w+)(?:\s+as\s+(\w+))?", taken):
                self.named[said or name] = (crate.replace("_", "-"), name)

    def line_of(self, offset):
        return bisect.bisect_right(self.line_starts, offset)

    def ships(self, offset):
        return not self.whole and not any(a <= offset < b for a, b in self.spans)


def sources_of(member, root, holds):
    """The files under the crate's `src` that ship and whose text `holds` what is looked for."""
    for path in sorted((member.folder / "src").rglob("*.rs")):
        if re.fullmatch(r"tests.*\.rs", path.name) or "tests" in path.relative_to(member.folder / "src").parts[:-1]:
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        if holds(text):
            yield Source(member.name, path.relative_to(root).as_posix(), text)


def names_of(member, root, wanted=None):
    """(file, line, name) of every `Name::new("<name>")` in the crate's code that ships; `wanted`: of these alone."""
    def said(text):
        return [m for m in _NAME.finditer(text) if wanted is None or m.group(1) in wanted]
    for f in sources_of(member, root, said):
        for m in said(f.text):
            if f.ships(m.start()) and f.code.startswith("Name::new", m.start()):
                yield f, f.line_of(m.start()), m.group(1)


@dataclass
class WireType:
    crate: str
    file: Source
    kind: str
    name: str
    start: int            # offset of its first attribute or doc comment line
    end: int              # offset after its last character
    line: int
    visibility: str
    derives: set
    members: list = field(default_factory=list)   # each member's text: no attribute, no `pub`, no path before a type
    shape: str = ""


def members_of(body):
    """The members of a type's body (brackets included) in masked code, each as plain text."""
    body = re.sub(r"\bpub(\([^)]*\))?\s", " ", _without_attributes(body[1:-1]))
    body = re.sub(r"\b(?:\w+\s*::\s*)+(\w+)", r"\1", body)
    out, depth, piece = [], 0, ""
    for c in body:
        depth += c in "{([<"
        depth -= c in "})]>"
        if c == "," and depth == 0:
            out.append(piece)
            piece = ""
        elif not c.isspace():
            piece += c
    out.append(piece)
    return [re.sub(r",(?=[})>])", "", m) for m in out if m]


def _without_attributes(code):
    out, i = "", 0
    while i < len(code):
        if code[i] == "#" and code[i + 1:].lstrip().startswith("["):
            i = rw.matching_close(code, code.index("[", i)) + 1
        else:
            out += code[i]
            i += 1
    return out


def types_of(f):
    """Every struct and enum of the file that ships and has members, with its derives (none: no derive)."""
    lines = f.text.split("\n")
    for m in _TYPE.finditer(f.code):
        line = f.line_of(m.start(2))
        if not f.ships(m.start(2)):
            continue
        close = rw.matching_close(f.code, m.end() - 1)
        end = close + 1
        if m.group(4) == "(":
            end = f.code.index(";", close) + 1
        first = _first_line(f, lines, line)
        head = f.code[f.line_starts[first - 1]:m.start()]
        derives = {d.strip().split("::")[-1] for group in _DERIVE.findall(head) for d in group.split(",") if d.strip()}
        yield WireType(f.crate, f, m.group(2), m.group(3), f.line_starts[first - 1], end, line,
                       (m.group(1) or "").strip(), derives, members_of(f.code[m.end() - 1:close + 1]))


def _first_line(f, lines, line):
    """The first line of the comment and the attributes that stand right above `line` (counted from 1)."""
    while line > 1:
        above = lines[line - 2]
        if above.lstrip().startswith("//") and not above.lstrip().startswith("//!"):
            line -= 1
        elif f.code[f.line_starts[line - 2]:f.line_starts[line - 1]].rstrip().endswith("]"):
            depth, at = 0, f.code.rindex("]", 0, f.line_starts[line - 1])
            while at > 0:
                depth += (f.code[at] == "]") - (f.code[at] == "[")
                if depth == 0:
                    break
                at -= 1
            if f.code[at - 1:at] != "#":
                break
            line = f.line_of(at)
        else:
            break
    return line


def is_wire(t):
    return bool({"Serialize", "Deserialize"} & t.derives)


class Forms:
    """The types of the workspace's packs and of its crates of published forms, each with its shape, and the names
    those crates hold."""

    def __init__(self, ws):
        self.ws = ws
        self.publisher = {}
        for m in ws.members:
            if m.name.startswith("forms-"):
                data = rw.tomllib.loads(m.manifest.read_text(encoding="utf-8"))
                self.publisher[m.name] = data["package"]["metadata"]["order"]["publisher"]
        self.by_crate, self.types = {}, []
        for m in ws.members:
            if m.is_pack or m.name in self.publisher:
                for f in sources_of(m, ws.root, lambda text: "erialize" in text):
                    for t in types_of(f):
                        self.types.append(t)
                        self.by_crate.setdefault(t.crate, {}).setdefault(t.name, []).append(t)
        self.published = [t for t in self.types if t.crate in self.publisher]
        for t in self.types:
            t.shape = self._shape(t, ())
        # Its publisher's kinds: the name -> the crate that holds it.
        self.names = {name: m.name for m in ws.members if m.name in self.publisher for _, _, name in names_of(m, ws.root)}

    def _held(self, t, name):
        """The type `name` as `t`'s file means it: of a crate of forms it takes the name from, of the file, of the
        file of its crate that stands nearest."""
        if name in t.file.named:
            crate, there = t.file.named[name]
            return self.by_crate.get(crate, {}).get(there, [None])[0]
        own = self.by_crate[t.crate].get(name, [])
        return max(own, key=lambda x: (x.file is t.file, len(os.path.commonprefix([x.file.relative, t.file.relative]))), default=None)

    def _shape(self, t, above):
        if t.shape:
            return t.shape
        if any(t is a for a in above):
            return "itself"
        def of(m):
            held = self._held(t, m.group(0))
            return self._shape(held, above + (t,)) if held else m.group(0)
        parts = []
        for member in t.members:
            # The first word of an enum's member is a case, never a type.
            head, rest = re.match(r"(\w*)(.*)", member, re.S).groups() if t.kind == "enum" else ("", member)
            parts.append(head + re.sub(r"\b[A-Z]\w*", of, rest))
        return hashlib.sha256(",".join([t.kind] + parts).encode()).hexdigest()[:16]

    def copies(self):
        """(the pack's type, the published type, "same" or "drifted")."""
        by_shape, by_name = {}, {}
        for p in self.published:
            by_shape.setdefault((p.kind, p.shape), []).append(p)
            by_name.setdefault((p.kind, p.name), []).append(p)
        for t in self.types:
            if t.crate in self.publisher or not is_wire(t) or "OWN FORM: " in t.file.text[t.start:t.end]:
                continue
            equal = by_shape.get((t.kind, t.shape), [])
            named = by_name.get((t.kind, t.name), [])
            same = [p for p in equal if p.name == t.name] or \
                [p for p in equal if len(t.members) >= self._telling(t) and self.publisher[p.crate] != t.crate]
            drifted = [p for p in named if self._drifted(t, p)]
            if same:
                yield t, same[0], "same"
            elif drifted:
                yield t, drifted[0], "drifted"

    def spelled(self):
        """(the pack's file, the line, the name) of every name of a crate of forms that a pack writes out again."""
        for m in self.ws.members:
            if m.is_pack:
                yield from names_of(m, self.ws.root, self.names)

    @staticmethod
    def _telling(t):
        """The members it takes for two types of different names to be no chance."""
        return 5 if t.kind == "enum" and all(re.fullmatch(r"\w+", m) for m in t.members) else 3

    @staticmethod
    def _drifted(t, named):
        short, long = sorted((t.members, named.members), key=len)
        return len(short) > 1 and long[:len(short)] == short


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--workspace", default=str(Path(__file__).resolve().parent.parent))
    ap.add_argument("--packs", default="")
    a = ap.parse_args()
    try:
        ws = rw.Workspace(Path(a.workspace))
        forms = Forms(ws)
    except (SystemExit, OSError, KeyError) as e:
        print(f"error: {e!r}", file=sys.stderr)
        return 2
    wanted = [p for p in a.packs.split(",") if p]
    unknown = [p for p in wanted if ws.member(p) is None]
    if unknown:
        print(f"error: no such pack: {' '.join(unknown)}", file=sys.stderr)
        return 2
    found = {}
    for t, published, how in forms.copies():
        said = f"{t.name} is {published.name} of {published.crate} again ({how})"
        found.setdefault(t.crate, []).append((t.file.relative, t.line, said))
    for file, line, name in forms.spelled():
        said = f"`{name}` is a name of {forms.names[name]} again (spelled)"
        found.setdefault(file.crate, []).append((file.relative, line, said))
    shown = wanted or sorted(found)
    for pack in shown:
        for path, line, said in sorted(found.get(pack, [])):
            if wanted:
                print(f"  {path}:{line} {said}")
    count = sum(len(found.get(p, [])) for p in shown)
    print(f"published forms: {len(forms.published)} types and {len(forms.names)} names in {len(forms.publisher)} crates; "
          f"{count} copies in {len([p for p in shown if found.get(p)])} of {len(shown)} packs looked at")
    if not wanted:
        for pack in shown:
            print(f"  {len(found[pack]):4} {pack}")
    return 1 if wanted and count else 0


if __name__ == "__main__":
    sys.exit(main())

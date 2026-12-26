#!/usr/bin/env python3
"""List the marks of the trial build: OPEN[...], CHOICE[...] and TRIAL[...] in the sources, and the
TRIAL points of the NOTES*.md files, with counts per id and per crate.

What it does
  Sources are the `*.rs` files and `Cargo.toml` files of every workspace member; a mark is the
  text `OPEN[<id>]`, `CHOICE[<id>]` or `TRIAL[<id>]` anywhere on a line (several ids inside one
  pair of brackets, split by commas, are several marks). Placeholders such as `OPEN[...]` are
  skipped.
  A TRIAL point of a NOTES*.md file (any folder of the workspace) is: every `TRIAL[<id>]` in it;
  a list item that starts with a bold id of the form `<notion>-<n>` (`- **store-15** ...`,
  `- **grant-1, the holder ...**`); and, under a heading "Not built as designed" or "Trial
  points", a top-level list item that starts in bold but has no id (counted as "no id").
  One point per id per file.
  It then compares: CHOICE ids against the `id` column of CHOICES.tsv (ids no code marks, and
  marks of ids the file does not have); OPEN ids against the open points ARCHITECTURE.md names;
  TRIAL ids of the code against the points of the NOTES files.

Arguments
  --workspace PATH   the workspace root (default: the folder above this tools folder)
  --choices PATH     the choices file of the design (default: CHOICES.tsv in the current folder; not compared when absent)
  --tsv              print one line per mark and per NOTES point instead of the counts:
                     kind, id, crate, file, line, text (kind NOTES_TRIAL for a point of a NOTES file)
  --strict           exit 1 when a CHOICE or OPEN id is unknown or a TRIAL id of the code has no
                     point in any NOTES file

Exit codes
  0  done (with --strict: and nothing unknown)   1  with --strict, something unknown
  2  the workspace cannot be read

Limits
  A text scan of lines: a mark split over two lines is not seen; a mark inside a string literal
  counts like one in a comment. A NOTES point written without a bold id at the head of its list
  item, and outside the two headings above, is not seen.
"""

from __future__ import annotations

import argparse
import csv
import re
import signal
import sys
from collections import Counter, defaultdict
from dataclasses import dataclass
from pathlib import Path

sys.dont_write_bytecode = True  # no __pycache__ beside the tools
sys.path.insert(0, str(Path(__file__).resolve().parent))
from rust_workspace import Workspace, default_workspace_root  # noqa: E402

# The design keeps its list of choices outside this repository: give the file with --choices to compare the ids.
DEFAULT_CHOICES = Path("CHOICES.tsv")

# The open points a mark may name (ARCHITECTURE.md, "Marks in the code").
KNOWN_OPEN_IDS = {
    "S1-Q1", "S1-Q2", "S1-Q3", "S3-Q1", "S3-Q2",
    "C-01", "C-03", "C-06", "C-07", "B2-01", "B2-02", "A2-01", "A2-04", "D1-05", "D2-01", "D2-02", "A2-02",
    # Later open points recorded in core/pack source marks (B18 core-run, scope-thread-of-a-row core-scope, G14 pack-task-types).
    "B18", "G14", "scope-thread-of-a-row",
}

MARK = re.compile(r"\b(OPEN|CHOICE|TRIAL)\[([^\]\n]*)\]")
VALID_ID = re.compile(r"[A-Za-z0-9][A-Za-z0-9.-]*")
PLACEHOLDER_ID = re.compile(r"[A-Za-z][A-Za-z-]*-[nNxX]")   # `TRIAL[vault-n]` in a text that explains the marks
NOTES_BOLD_ID = re.compile(r"^\s*(?:[-*+]|\d+\.)\s+\*\*(?:TRIAL\[)?([a-z][a-z0-9]*(?:-[a-z][a-z0-9]*)*-\d+[a-z]?)\b")
NOTES_TOP_ITEM_BOLD = re.compile(r"^(?:[-*+]|\d+\.)\s+\*\*")
POINT_HEADING = re.compile(r"^#{1,6}\s+.*\b(not built as designed|trial points)\b", re.IGNORECASE)
HEADING = re.compile(r"^#{1,6}\s")


@dataclass
class Mark:
    kind: str
    id: str
    crate: str
    file: str
    line: int
    text: str


def split_ids(inside: str) -> list[str]:
    return [p for p in re.split(r"[,;/\s]+", inside.strip())
            if VALID_ID.fullmatch(p) and not PLACEHOLDER_ID.fullmatch(p)]


def collect(workspace: Workspace) -> tuple[list[Mark], list[Mark]]:
    marks: list[Mark] = []
    for member in workspace.members:
        for path in workspace.walk(member.folder, (".rs", "Cargo.toml")):
            if workspace.member_of(path.resolve()) is not member:
                continue
            text = path.read_text(encoding="utf-8", errors="replace")
            for number, line in enumerate(text.split("\n"), start=1):
                for m in MARK.finditer(line):
                    rest = line[m.end():].lstrip(" :-").strip() or line.strip()
                    for mark_id in split_ids(m.group(2)):
                        marks.append(Mark(m.group(1), mark_id, member.name, workspace.relative(path), number, rest))
    points: list[Mark] = []
    for path in workspace.walk(workspace.root, (".md",)):
        if not path.name.startswith("NOTES"):
            continue
        member = workspace.member_of(path.resolve())
        crate = member.name if member else "-"
        seen: set[str] = set()
        in_point_section = False
        for number, line in enumerate(path.read_text(encoding="utf-8", errors="replace").split("\n"), start=1):
            if HEADING.match(line):
                in_point_section = bool(POINT_HEADING.match(line))
            found = [i for m in MARK.finditer(line) if m.group(1) == "TRIAL" for i in split_ids(m.group(2))]
            head = NOTES_BOLD_ID.match(line)
            if head:
                found.insert(0, head.group(1))
            for point_id in found:
                if point_id not in seen:
                    seen.add(point_id)
                    points.append(Mark("NOTES_TRIAL", point_id, crate, workspace.relative(path), number,
                                       line.strip()[:200]))
            if not found and in_point_section and NOTES_TOP_ITEM_BOLD.match(line):
                points.append(Mark("NOTES_TRIAL", "-", crate, workspace.relative(path), number, line.strip()[:200]))
    return marks, points


def read_choice_ids(path: Path) -> list[str] | None:
    if not path.is_file():
        return None
    with path.open(encoding="utf-8", newline="") as handle:
        return [row["id"].strip() for row in csv.DictReader(handle, delimiter="\t") if row.get("id")]


def choice_sort_key(choice_id: str):
    m = re.fullmatch(r"C(\d+)", choice_id)
    return (0, int(m.group(1)), "") if m else (1, 0, choice_id)


def compress_choice_ids(ids: list[str]) -> str:
    """C1 C2 C3 C7 -> C1-C3 C7."""
    numbers = sorted(int(i[1:]) for i in ids if re.fullmatch(r"C\d+", i))
    others = sorted(i for i in ids if not re.fullmatch(r"C\d+", i))
    parts = []
    k = 0
    while k < len(numbers):
        j = k
        while j + 1 < len(numbers) and numbers[j + 1] == numbers[j] + 1:
            j += 1
        parts.append(f"C{numbers[k]}" if j == k else f"C{numbers[k]}-C{numbers[j]}")
        k = j + 1
    return " ".join(parts + others) or "none"


def wrap(items: list[str], indent: str = "  ", width: int = 110) -> str:
    lines, current = [], indent
    for item in items:
        if len(current) + len(item) + 1 > width and current.strip():
            lines.append(current.rstrip())
            current = indent
        current += item + "  "
    if current.strip():
        lines.append(current.rstrip())
    return "\n".join(lines) or indent + "none"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--workspace", type=Path, default=default_workspace_root(__file__))
    parser.add_argument("--choices", type=Path, default=DEFAULT_CHOICES)
    parser.add_argument("--tsv", action="store_true")
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args()
    try:
        workspace = Workspace(args.workspace)
    except SystemExit as error:
        print(error, file=sys.stderr)
        return 2
    marks, points = collect(workspace)

    if args.tsv:
        print("kind\tid\tcrate\tfile\tline\ttext")
        for m in marks + points:
            text = m.text.replace("\t", " ")
            print(f"{m.kind}\t{m.id}\t{m.crate}\t{m.file}\t{m.line}\t{text}")
    choice_ids = read_choice_ids(args.choices)
    code_ids = {kind: {m.id for m in marks if m.kind == kind} for kind in ("OPEN", "CHOICE", "TRIAL")}
    point_ids = {p.id for p in points if p.id != "-"}
    unknown_choices = sorted(code_ids["CHOICE"] - set(choice_ids or []), key=choice_sort_key) if choice_ids is not None else []
    unmarked_choices = [c for c in (choice_ids or []) if c not in code_ids["CHOICE"]]
    unknown_open = sorted(code_ids["OPEN"] - KNOWN_OPEN_IDS)
    trial_without_point = sorted(code_ids["TRIAL"] - point_ids)
    points_without_mark = sorted(point_ids - code_ids["TRIAL"])
    problems = bool(unknown_choices or unknown_open or trial_without_point)
    if args.tsv:
        return 1 if (args.strict and problems) else 0

    print(f"Marks of the trial build in {workspace.root}")
    print()
    print("Totals (marks in the sources; distinct ids):")
    for kind in ("OPEN", "CHOICE", "TRIAL"):
        mine = [m for m in marks if m.kind == kind]
        print(f"  {kind:<7} {len(mine):>4} marks  {len(code_ids[kind]):>4} ids")
    with_id = [p for p in points if p.id != "-"]
    print(f"  NOTES   {len(points):>4} TRIAL points in {len({p.file for p in points})} NOTES files "
          f"({len(with_id)} with an id, {len(points) - len(with_id)} with no id)")
    print()

    print("Per crate:")
    rows = [("crate", "OPEN", "CHOICE", "TRIAL", "TRIAL ids", "NOTES points", "no id")]
    crates = sorted({m.crate for m in marks} | {p.crate for p in points} | {m.name for m in workspace.members})
    for crate in crates:
        count = Counter(m.kind for m in marks if m.crate == crate)
        trial_ids = {m.id for m in marks if m.crate == crate and m.kind == "TRIAL"}
        mine = [p for p in points if p.crate == crate]
        rows.append((crate, str(count["OPEN"]), str(count["CHOICE"]), str(count["TRIAL"]), str(len(trial_ids)),
                     str(len(mine)), str(sum(1 for p in mine if p.id == "-"))))
    total = ("all",) + tuple(str(sum(int(r[k]) for r in rows[1:])) for k in range(1, 7))
    rows.append(total)
    widths = [max(len(r[k]) for r in rows) for k in range(7)]
    for k, r in enumerate(rows):
        print("  " + "  ".join(r[0].ljust(widths[0]) if i == 0 else r[i].rjust(widths[i]) for i in range(7)))
        if k == 0 or k == len(rows) - 2:
            print("  " + "-" * (sum(widths) + 12))
    print()

    for kind in ("OPEN", "CHOICE", "TRIAL"):
        per_id: dict[str, list[Mark]] = defaultdict(list)
        for m in marks:
            if m.kind == kind:
                per_id[m.id].append(m)
        key = choice_sort_key if kind == "CHOICE" else (lambda i: (re.sub(r"\d+", "", i), [int(x) for x in re.findall(r"\d+", i)], i))
        print(f"{kind} marks per id (id: marks, crates):")
        items = []
        for mark_id in sorted(per_id, key=key):
            crates_of = sorted({m.crate.removeprefix("core-") for m in per_id[mark_id]})
            items.append(f"{mark_id}: {len(per_id[mark_id])} ({' '.join(crates_of)})")
        print(wrap(items))
        print()

    print("Checks:")
    if choice_ids is None:
        print(f"  CHOICES file not found: {args.choices} (the CHOICE ids were not compared)")
    else:
        print(f"  CHOICE ids marked in code but not in {args.choices.name}: {' '.join(unknown_choices) or 'none'}")
        print(f"  choices of {args.choices.name} that no code marks ({len(unmarked_choices)} of {len(choice_ids)}):")
        print(wrap([compress_choice_ids(unmarked_choices)], indent="    "))
    print(f"  OPEN ids not among the open points of ARCHITECTURE.md: {' '.join(unknown_open) or 'none'}")
    print(f"  TRIAL ids marked in code with no point in any NOTES file ({len(trial_without_point)}):")
    print(wrap(trial_without_point, indent="    "))
    print(f"  TRIAL points of NOTES files that no code marks ({len(points_without_mark)}; no fault):")
    print(wrap(points_without_mark, indent="    "))
    no_id = [p for p in points if p.id == "-"]
    if no_id:
        print(f"  TRIAL points with no id ({len(no_id)}):")
        for p in no_id:
            print(f"    {p.file}:{p.line}  {p.text[:90]}")
    return 1 if (args.strict and problems) else 0


if __name__ == "__main__":
    signal.signal(signal.SIGPIPE, signal.SIG_DFL)
    sys.exit(main())

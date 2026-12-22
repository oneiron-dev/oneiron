"""One inventory for the resident's notes, room records and first seat copy, and the one rule of what no move can carry."""

import codecs
from itertools import chain
import json
import os
from pathlib import Path
import re
import shutil
import stat
import sys


PAGES = ("CHARTER.MD", "CLAUDE.MD", "AGENTS.MD", "GEMINI.MD", "BRIEF.MD")
# What tools/m3/move_company_in.sh reads at a company's top.
COMPANY_READS = re.compile(
    r"(CHARTER|TURN-LEAD|CLAUDE|AGENTS|PLAN|HANDOVER|STATE|REQUEST-ANSWERS|TURN-CONTEXT|ASK-THE-OWNER)\.md"
    r"|(TURN-PROMPT|ORDER-|FROM-).*\.md|(loop|turns)\.log|LOOP-STATE\.json")
CHUNK = 1 << 20  # what is held of a file at a time while it is read; it bounds no file
OVER = "over the ceiling M3_MAX_FILE_BYTES="
BINARY = "binary (NUL)"


def ceiling():
    """The most bytes a file may have, set by the caller. Unset or 0: none, and no file stays out for its size."""
    value = os.environ.get("M3_MAX_FILE_BYTES", "")
    if not re.fullmatch("[0-9]*", value):
        sys.exit(f"M3_MAX_FILE_BYTES is a whole number of bytes (unset or 0: no ceiling), not {value!r}")
    return int(value or 0)


def over(size, most):
    return f"{OVER}{most} ({size} bytes)" if most and size > most else None


def no_file(info):
    if stat.S_ISLNK(info.st_mode):
        return "symlink"
    return None if stat.S_ISREG(info.st_mode) else "not a regular file"


def no_text(path):
    """Why the file's bytes are no text (None: they are) and how many were read. A NUL anywhere says binary."""
    cause, size, utf8 = None, 0, codecs.getincrementaldecoder("utf-8")()
    with path.open("rb") as src:
        while True:
            chunk = src.read(CHUNK)
            size += len(chunk)
            if b"\0" in chunk:
                return BINARY, size
            if not cause:
                try:
                    utf8.decode(chunk, final=not chunk)
                except UnicodeDecodeError:
                    cause = "non-UTF-8"
            if not chunk:
                return cause, size


def real_child(old, folder):
    # Do not resolve a shortcut to an otherwise acceptable directory.
    if old not in folder.parents or old.is_symlink():
        return False
    path = old
    for part in folder.relative_to(old).parts:
        path /= part
        try:
            if part.startswith(".") or not stat.S_ISDIR(path.lstat().st_mode):
                return False
        except OSError:
            return False
    return True


def working_folders(old, records, args):
    """Intersect the standing page's whole paths with the requested directories."""
    pages = []
    named = {}
    with records.open(encoding="utf-8") as lines:
        for line in lines:
            file, _, value = line.rstrip("\n").partition("\t")
            if file.startswith("page "):
                name = file[5:]
                if name.upper() in PAGES and stat.S_ISREG((old / name).lstat().st_mode):
                    pages.append(name)
            elif file in pages and value.startswith("/"):
                named.setdefault(Path(value), file)

    default = next((p for p in pages if p.upper() == "BRIEF.MD"), pages[0] if pages else "BRIEF.md")
    working = set()
    for arg in args:
        folder = Path(arg).absolute()
        if folder not in named or not real_child(old, folder):
            page = named.get(folder, next(iter(named.values()), default))
            sys.exit(f'resident.working_not_on_page: {page} needs "working folder: {folder}" '
                     'for a real, non-private directory below the old seat (no symlinks)')
        working.add(folder)
    return named, working


def skip(path, cause, out=None):
    print(f"not carried: {json.dumps(str(path))} {cause}", file=out)


def count_branch(branch, working):
    """Only metadata here. Separately granted roots are inventoried on their own."""
    count = 0
    pending = [branch]
    while pending:
        with os.scandir(pending.pop()) as entries:
            for entry in entries:
                mode = entry.stat(follow_symlinks=False).st_mode
                if stat.S_ISREG(mode):
                    count += 1
                elif stat.S_ISDIR(mode) and not entry.name.startswith("."):
                    child = Path(entry.path)
                    if child not in working:
                        pending.append(child)
    return count


def ungranted(folder, named):
    return "working folder " + ("not given by --working" if folder in named else "not named on page")


def omitted(old, folder, named, count):
    unit = "file" if count == 1 else "files"
    skip(folder.relative_to(old), f"{ungranted(folder, named)}; {count} {unit}")


def local_files(old, named, working):
    # A grant covers exactly one level. Only the two built-in routes can add
    # roots here; they admit direct Markdown files, not the rest of the work.
    roots = [*sorted(working, reverse=True), old]
    while roots:
        folder = roots.pop()
        markdown_only = folder != old and folder not in working
        for path in sorted(folder.iterdir()):
            rel = path.relative_to(old)
            info = path.lstat()
            if stat.S_ISDIR(info.st_mode):
                if path in working:
                    continue
                if path.name.startswith("."):
                    skip(rel, "private boundary")
                elif rel in (Path("memory"), Path("journal")):
                    roots.append(path)
                else:
                    omitted(old, path, named, count_branch(path, working))
            elif markdown_only and not path.name.endswith(".md"):
                skip(rel, no_file(info) or f"not Markdown; {ungranted(folder, named)}")
            else:
                yield path, rel, info


def memory_files(old, roots):
    # The caller checked --memory against the page. It cannot grant access
    # into an omitted branch, even via an alias of the old seat.
    for folder in dict.fromkeys(Path(arg).absolute() for arg in roots if arg):
        if folder == old / "memory":
            continue
        if folder.is_symlink():
            skip(folder, "symlink")
            continue
        if folder.resolve(strict=True).is_relative_to(old.resolve(strict=True)):
            sys.exit(f"--memory must be outside the old seat: {folder}")
        for path in sorted(folder.iterdir()):
            info = path.lstat()
            if stat.S_ISDIR(info.st_mode):
                skip(path, "subfolder of a memory folder")
            elif path.name.endswith(".md"):
                yield path, path, info
            else:
                skip(path, no_file(info) or "not Markdown")


def exclusion(path, report, info, most):
    cause = no_file(info)
    if cause:
        return cause
    if path.name.startswith("."):
        return "private boundary"
    if path.name == "MEMORY.md" and (report.is_absolute() or report.parent == Path("memory")):
        return "memory index"
    cause = over(info.st_size, most)
    if cause:
        return cause
    try:
        str(report).encode("utf-8")
    except UnicodeEncodeError:
        return "non-UTF-8 name"
    cause, size = no_text(path)
    if cause != BINARY and size != info.st_size:
        sys.exit(f"file changed during inventory: {report}")
    return cause


def no_copy(path, rel, company, most):
    """Why a file stays out of a rehearsal's copy (None: it goes in). A company's move replaces the bytes that are no UTF-8, so
    what it reads goes in as it is: COMPANY_READS at the top, and all that the caller lists below it."""
    info = path.lstat()
    cause = no_file(info)
    if not cause and company and rel.name.startswith("."):
        cause = "private boundary"
    cause = cause or over(info.st_size, most)
    if cause or company and (len(rel.parts) > 1 or COMPANY_READS.fullmatch(rel.name)):
        return cause
    return no_text(path)[0]


def copy(old, new, left, company):
    """A rehearsal's copy: of the paths on standard input (below old, each ended by a NUL) those a move can carry go to new at
    the same paths, whatever their size, and are listed on standard output, a line each. Each other one is named with its
    cause, a line in the file left."""
    most = ceiling()
    with left.open("a", encoding="utf-8") as out:
        for name in filter(None, sys.stdin.buffer.read().split(b"\0")):
            rel = Path(os.fsdecode(name))
            cause = no_copy(old / rel, rel, company, most)
            if cause:
                skip(rel, cause, out)
                continue
            (new / rel).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(old / rel, new / rel)
            sys.stdout.buffer.write(name + b"\n")


def note_rows(old, local, pages, outside):
    """Keep the original order. Top-level letters start as fallback documents."""
    remaining = local.difference(pages)
    rows = []

    def take(kind, rel):
        if rel in remaining:
            remaining.remove(rel)
            rows.append([kind, str(old / rel), rel, rel])

    handover = next((name for name in ("HANDOVER.md", "handover.md") if name in remaining), None)
    if handover:
        take("plan", handover)
    take("observation" if handover else "plan", "STATE.md")
    take("observation", "PROGRESS.md")
    ordered = sorted(remaining)
    for rel in ordered:
        if rel.endswith(".md") and Path(rel).parent == Path("memory"):
            take("memory", rel)
    take("diary", "JOURNAL.md")
    for rel in ordered:
        if rel.endswith(".md") and Path(rel).parent == Path("journal"):
            take("diary", rel)
    for path in outside:
        rows.append(["memory", str(path), str(path), f"memory of {path.parent.name}/{path.name}"])
    for rel in ordered:
        take("document", rel)
    return rows


def main(old, temp, args):
    split = args.index("--working")
    named, working = working_folders(old, temp / "page.working", args[split + 1:])
    most = ceiling()
    local = set()
    outside = []
    too_big = 0
    inputs = chain(local_files(old, named, working), memory_files(old, args[:split]))
    for path, report, info in inputs:
        cause = exclusion(path, report, info, most)
        if cause:
            skip(report, cause)
            too_big += cause.startswith(OVER)
        elif report.is_absolute():
            outside.append(path)
        else:
            local.add(str(report))

    top = sorted(name for name in local if "/" not in name)
    pages = [name for name in top if name.upper() in PAGES]
    copy = local.union(str(folder.relative_to(old)) for folder in working)
    for rel in list(copy):
        copy.update(str(p) for p in Path(rel).parents if p != Path("."))
    outputs = {"copy": sorted(copy), "pages": pages, "top": top, "over": too_big,
               "files": note_rows(old, local, pages, outside)}
    for name, value in outputs.items():
        (temp / f"res.{name}").write_text(json.dumps(value, ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    try:
        if sys.argv[1] == "--copy":
            copy(*map(Path, sys.argv[2:5]), sys.argv[5:] == ["--company"])
        else:
            main(Path(sys.argv[1]).absolute(), Path(sys.argv[2]), sys.argv[3:])
    except OSError as error:
        sys.exit(f"inventory failed: {error}")

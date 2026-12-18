"""One inventory for the resident's notes, room records and first seat copy."""

from itertools import chain
import json
import os
from pathlib import Path
import stat
import sys


PAGES = ("CHARTER.MD", "CLAUDE.MD", "AGENTS.MD", "GEMINI.MD", "BRIEF.MD")
LIMIT = 1 << 20
OVER = "over 1 MiB"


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


def skip(path, cause):
    print(f"not carried: {json.dumps(str(path))} {cause}")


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


def omitted(old, folder, named, count):
    reason = "not given by --working" if folder in named else "not named on page"
    unit = "file" if count == 1 else "files"
    skip(folder.relative_to(old), f"working folder {reason}; {count} {unit}")


def local_files(old, named, working):
    # A grant covers exactly one level. Only the two built-in routes can add
    # roots here; they admit direct Markdown files, not the rest of the work.
    roots = [*sorted(working, reverse=True), old]
    while roots:
        folder = roots.pop()
        markdown_only = folder != old and folder not in working
        other = 0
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
                other += stat.S_ISREG(info.st_mode)
            else:
                yield path, rel, info
        if other:
            omitted(old, folder, named, other)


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
            if path.name.endswith(".md"):
                yield path, path, path.lstat()


def exclusion(path, report, info):
    if stat.S_ISLNK(info.st_mode):
        return "symlink"
    if not stat.S_ISREG(info.st_mode):
        return "not a regular file"
    if path.name.startswith("."):
        return "private boundary"
    if path.name == "MEMORY.md" and (report.is_absolute() or report.parent == Path("memory")):
        return "memory index"
    if info.st_size > LIMIT:
        return OVER
    try:
        str(report).encode("utf-8")
    except UnicodeEncodeError:
        return "non-UTF-8 name"
    with path.open("rb") as src:
        data = src.read(LIMIT + 1)
    if len(data) != info.st_size:
        sys.exit(f"file changed during inventory: {report}")
    if b"\0" in data:
        return "binary (NUL)"
    try:
        data.decode("utf-8")
    except UnicodeDecodeError:
        return "non-UTF-8"
    return None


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
    local = set()
    outside = []
    over = 0
    inputs = chain(local_files(old, named, working), memory_files(old, args[:split]))
    for path, report, info in inputs:
        cause = exclusion(path, report, info)
        if cause:
            skip(report, cause)
            over += cause == OVER
        elif report.is_absolute():
            outside.append(path)
        else:
            local.add(str(report))

    top = sorted(name for name in local if "/" not in name)
    pages = [name for name in top if name.upper() in PAGES]
    copy = local.union(str(folder.relative_to(old)) for folder in working)
    for rel in list(copy):
        copy.update(str(p) for p in Path(rel).parents if p != Path("."))
    outputs = {"copy": sorted(copy), "pages": pages, "top": top, "over": over,
               "files": note_rows(old, local, pages, outside)}
    for name, value in outputs.items():
        (temp / f"res.{name}").write_text(json.dumps(value, ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    try:
        main(Path(sys.argv[1]).absolute(), Path(sys.argv[2]), sys.argv[3:])
    except OSError as error:
        sys.exit(f"inventory failed: {error.strerror}")

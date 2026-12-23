"""Report mend notices for one visible memory snapshot, without opening links."""

import json
import re
import sys
from urllib.parse import unquote


INDEX = "MEMORY.md"
NOTE_TYPES = {"user", "feedback", "project", "reference", "hub"}
LOG = re.compile(r"(?:logs?(?:[-_].+)?|.+[-_]log)\.md", re.IGNORECASE)
LINK = re.compile(
    r"\[\[(?P<wiki>[^\[\]]+)\]\]"
    r"|\[[^\[\]]*\]\((?P<markdown>(?:[^()]|\([^()]*\))*)\)"
)


def scalar(value):
    value = value.strip()
    if value.startswith(("'", '"')):
        quoted, end, _ = value[1:].rpartition(value[0])
        return quoted.strip() if end else ""
    value = re.split(r"(?:^|\s)#", value, maxsplit=1)[0].strip()
    return "" if value.lower() in {"null", "~"} else value


def fields(lines):
    """Read the note's scalar keys and the type directly under metadata."""
    result = {}
    parent = None
    metadata_indent = None
    for line in lines:
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        key, _, value = line.strip().partition(":")
        key = key.strip()
        if line[0].isspace():
            if parent == "metadata":
                indent = len(line) - len(line.lstrip())
                metadata_indent = metadata_indent or indent
                if indent == metadata_indent and key == "type":
                    result["metadata.type"] = scalar(value)
            continue
        parent = key
        result[key] = scalar(value)
        if key == "metadata" and value.strip().startswith("{"):
            match = re.search(r"[{,]\s*['\"]?type['\"]?\s*:\s*([^,}]+)", value)
            if match:
                result["metadata.type"] = scalar(match[1])
    return result


def split_note(text):
    lines = text.removeprefix("\ufeff").splitlines()
    if lines and lines[0].rstrip() == "---":
        for i in range(1, len(lines)):
            if lines[i].rstrip() in {"---", "..."}:
                return fields(lines[1:i]), lines[i + 1:]
    return {}, lines


def valid_header(name, header, kind):
    if name == INDEX or name.lower() == "readme.md" or LOG.fullmatch(name):
        return True
    return header.get("name") and header.get("description") and kind in NOTE_TYPES


def local_target(match):
    wiki = match["wiki"]
    if wiki:
        target = wiki.partition("|")[0].partition("^")[0].strip()
    else:
        target = match["markdown"].strip()
        if target.startswith("<"):
            target = target[1:].partition(">")[0]
        else:
            target = re.split(r"\s['\"(]", target, maxsplit=1)[0]
    if re.match(r"[a-zA-Z][\w+.-]*:|//", target):
        return None
    path = target.partition("#")[0].partition("?")[0].strip()
    name = unquote(path).rsplit("/", 1)[-1]
    if name.lower().endswith(".md"):
        return name
    if wiki and name:
        return name + ".md"
    return None


def linked_lines(lines):
    """Keep the original line for byte counts, but skip links shown as code."""
    fence = None
    for line in lines:
        if fence:
            if line.strip().startswith(fence) and not line.strip().strip(fence[0]):
                fence = None
            continue
        opening = re.match(r"\s*(`{3,}|~{3,})", line)
        if opening:
            fence = opening[1]
            continue
        prose = re.sub(r"`[^`]*`", "", line)
        targets = {local_target(link) for link in LINK.finditer(prose)}
        if targets:
            yield line, targets - {None}


def reachable(edges):
    seen = set()
    pending = [INDEX]
    while pending:
        page = pending.pop()
        if page not in seen:
            seen.add(page)
            pending.extend(edges.get(page, ()))
    return seen


def check(pages, limits):
    notices = set()
    edges = {}
    if INDEX not in pages:
        notices.add((INDEX, "missing"))
    for name, text in pages.items():
        index = name == INDEX
        # A limit the settings do not name is no limit.
        limit = limits.get("index_bytes" if index else "page_bytes")
        if limit is not None and len(text.encode("utf-8")) > limit:
            notices.add((name, "size"))

        header, lines = split_note(text)
        kind = header.get("type") or header.get("metadata.type")
        if not valid_header(name, header, kind):
            notices.add((name, "header"))

        links = set()
        for line, targets in linked_lines(lines):
            links.update(targets)
            most = limits.get("link_bytes") if index else None
            if most is not None and len(line.encode("utf-8")) > most:
                notices.add((name, "line"))
        if index and any(LOG.fullmatch(target) for target in links):
            notices.add((name, "log"))
        if any(target not in pages for target in links):
            notices.add((name, "link"))
        # All pages can have broken links, but only the index and hubs extend reach.
        if index or name.startswith("hub-") or kind == "hub":
            edges[name] = links

    notices.update((name, "orphan") for name in pages.keys() - reachable(edges))
    return sorted(notices)


if __name__ == "__main__":
    snapshot = json.load(sys.stdin.buffer)
    print(json.dumps(check(snapshot["pages"], snapshot["limits"])))

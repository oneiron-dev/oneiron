#!/usr/bin/env python3
"""outbox.py preflight: from one completed success, the private, immutable delivery manifest of that lead's answer.

    python3 -I tools/house/kit/outbox.py preflight < frame

THE FRAME: one JSON object on stdin, {vault, place, room, lead, phase, source, revision, settings, input}.
`settings.phone` gives `policy_revision` (what the scanner must answer) and `outbox_items` (the most items of one
automatic batch); neither is compiled in. Optional `settings.phone` budgets (`outbox_mib`/`outbox_bytes`,
`photo_mib`/`photo_bytes`, `panel_px`, `chunk_bytes`) are honored when present. `input` gives `binding`, `turn`,
`request`, `digest`, `mode` and `status`, and no host path:
  status  completed success ("success", "completed", "complete", "completed_success", "succeeded", "done", "ok", ...);
          any other (failed, stopped, incomplete, ...) emits no plan.
  mode    automatic batch ("batch", "auto", "automatic", ...), dry plan ("dry", "dry_run", "dry-run", ... or
          input.dry=true), send-photo ({"photo": NAME} or "photo"/"send-photo" with optional relative name), or direct
          document ({"document": NAME} or "document"/"direct-document" with optional relative name). Any supplied
          relative name stays strictly inside the profile root (traversal and host paths are refused).
THE ENVIRONMENT: ONEIRON_PROGRAM (the linked program, run directly by absolute path and never searched on PATH),
ONEIRON_DOOR (the only variable that program is given), ONEIRON_AS (the key folder that proves every store, as
`--as`: without it nothing is released, for no call is carried unproved), ONEIRON_KIT_PROFILE and ONEIRON_CONTROL_FD.
No other variable is read.
THE PROFILE: ONEIRON_KIT_PROFILE names one read-only JSON file: `outbox_root` (the approved root, absolute),
`transfer_place` (the place the pins are stored at) and `scanner_fd` (the integer inherited scanner descriptor).

THE SNAPSHOT. Each entry of the root (in name order; hidden entries and `*.caption` files are no items) is read once
through the root's descriptor: lstat by `dir_fd`, open with O_NOFOLLOW, the descriptor's device and inode compared with
what lstat saw before and after reading, all bytes read once, then nothing of the file is read again. A symlink, a
folder, a special or empty file, a swap or a file that changed while read is refused. The bytes must match what the
name's extension says, an archive must open with no locked (encrypted) member, and a photo's header/structure must
read. `<name>.caption` (or `<stem>.caption`) beside a file is its caption: its first line alone is sent and scanned.
THE SCAN. Over the inherited `scanner_fd`, one JSON line `{"data": <base64>}` out and one line `{"verdict": "clean" |
"hit", "revision": ...}` back, for each of: the file's name, its caption's first line, its whole bytes, its whole
text in UTF-8 when the bytes are text in another encoding (UTF-16, a byte order mark), the joined text runs of Office
XML (`<w:t>` and the like, split across tags), the text of XML with comments/CDATA/attributes/tags handled (and again
for XML nested inside XML/attributes/comments), each archive member's name, comment and bytes, the archive's comment,
nested archives, compressed PNG text chunks, PDF compressed streams, JSON unescaped text, each generated panel, and
every name a part of the file may be stored under (a panel's, a chunk's, a chunk index's). One hit holds the file
back. A scanner that is missing, ends, answers no JSON or answers a revision other than `policy_revision` holds the
whole plan: nothing is written. No reply, reason, artifact or name written here ever echoes what was hit.
THE PLAN. Clean eligible files in name order; the caption goes with the file's first item; a tall PNG is cut into PNG
panels top-down (a tall photo this does not cut, or a photo over the photo limit or with more panels than a batch
holds, goes whole as a document). An automatic batch takes files while their items fit in `outbox_items`; the rest wait
in order. A dry plan writes and moves nothing, and no run moves, renames or removes a file of the root.
THE RELEASE. Before each store, `go <source>\n` goes out on ONEIRON_CONTROL_FD; the peer answers `stop` or the current
source revision as JSON. Only an answer equal, as JSON, to the frame's `revision` releases the next part; `stop`, EOF,
another revision or a non-JSON line releases nothing more, and the run is then not done. Each item is stored as a
private artifact via `artifacts.upload` at `transfer_place` through ONEIRON_PROGRAM (a part over the chunk threshold
as chunks, then their index: the chunks' pins, the whole's size, SHA-256 digest and media type); nothing is published
or sent remotely. Last, the delivery `{binding, room, lead, turn, request, digest, files}` is stored the same way and
its pin `{artifact, version, hash, bytes}` is the one ref. A pin is what `artifacts.upload` answered, as the program
wrote it: `artifact` the stored file's id (its `file`), `version` its number, `hash` the hash of the version's whole
bytes (32 numbers, as `artifacts.read` names the whole) and `bytes` their length. Each entry of `files` is a pin
(the item's own, or a chunked part's index) and `kind` ("photo" or "document"), `caption`, `panel` (`{index, count,
top, height}` or null) and `policy_revision`; a chunked part's entry adds `chunks`, `whole_bytes`, `whole_digest` and
`digest_alg`.
THE TURN. Before scanning or storing, `talk.read.room` is called at `frame.place` through ONEIRON_PROGRAM (`--as`
ONEIRON_AS, env ONEIRON_DOOR alone) to verify `input.turn` exists in `frame.room`, was authored by `frame.lead`, has
`end == "Complete"`, and its messages' UTF-8 text joined with no separator hashes (SHA-256 hex) to `input.digest`.
THE REPLY: one JSON line on stdout, `{state, refs, reason}` with state in ("done", "waiting", "refused", "unknown")
and `reason` matching `[A-Za-z0-9._:-]{1,100}` (exit 0 on `preflight`).
"""
import base64
import bz2
import errno
import gzip
import hashlib
import html
import io
import json
import lzma
import os
import re
import select
import stat
import struct
import subprocess
import sys
import tarfile
import time
import zipfile
import zlib

CAPTION = ".caption"
DELIVERY = ("outbox-delivery.json", "application/json")
FILE_DEFAULT_MOST = 45 * 1024 * 1024  # default outbox_mib = 45 MiB
FILE_CEILING_MOST = 60 * 1024 * 1024  # stay safely under core-gate's 64 MiB default
CHUNK_THRESHOLD = 16 * 1024 * 1024  # files <= 16 MiB stored whole; larger chunked with whole digest
CHUNK_SIZE = 4 * 1024 * 1024
CAPTION_FILE_MOST = 64 * 1024
CAPTION_MOST = 1024
PHOTO_DEFAULT_MOST = 10 * 1024 * 1024  # default photo_mib = 10 MiB
PHOTO_DIM_SUM_MOST = 10_000
PHOTO_WIDE_RATIO_MOST = 20
PANEL_DEFAULT_PX = 1800
TALL = 2  # a photo higher than TALL widths is cut into panels top-down
PIXELS_MOST = 48 * 1024 * 1024  # max raw pixel bytes when cutting PNG panels
MEMBERS_MOST = 512
INFLATED_MOST = 64 * 1024 * 1024
NESTING_MOST = 3
LINE_MOST = 64 * 1024
WAIT_SECONDS = 30
STORE_SECONDS = 120
UPLOAD_NAME_MOST = 512
PNG = b"\x89PNG\r\n\x1a\n"
ZIP = (b"PK\x03\x04", b"PK\x05\x06")
GZIP = b"\x1f\x8b"
BZIP2 = b"BZh"
XZ = b"\xfd7zXZ\x00"
FRAME = ("vault", "place", "room", "lead", "phase", "source", "revision", "settings", "input")
INPUT = ("binding", "turn", "request", "digest", "mode", "status")
FORBIDDEN_INPUT = frozenset({
    "outbox_root", "transfer_place", "scanner_fd", "host_path", "host_root",
    "root", "root_dir", "root_path", "outbox_dir", "outbox_path", "outbox",
    "dir", "directory", "folder", "base_dir", "workdir", "cwd",
    "file_path", "source_path", "abs_path", "absolute_path",
})
ALLOWED_NONPATH_INPUT = frozenset({
    "binding", "turn", "request", "digest", "mode", "status",
    "dry", "dry_run", "dry_plan", "approved", "caption",
})
SINGLE_NAME_KEYS = (
    "file", "name", "path", "target", "item", "filename", "relpath", "rel_path", "relative_path", "relative_name",
    "photo", "document", "media", "attachment", "entry",
)
MULTI_NAME_KEYS = (
    "files", "items", "names", "paths", "targets", "filenames", "photos", "documents", "attachments", "entries",
)
DRY_FLAG_KEYS = ("dry", "dry_run", "dry_plan")
MODE_KIND_KEYS = ("kind", "type", "mode", "action", "op")
ENVIRONMENT = ("ONEIRON_PROGRAM", "ONEIRON_DOOR", "ONEIRON_AS", "ONEIRON_KIT_PROFILE", "ONEIRON_CONTROL_FD")
SUCCESS_STATUSES = frozenset({
    "success", "completed", "complete", "completed_success", "complete_success", "completed_ok",
    "succeeded", "done", "ok", "finished", "passed",
})
BATCH_MODES = frozenset({
    "batch", "auto", "automatic", "auto_batch", "automatic_batch", "automatic_batches", "auto_batches",
    "outbox", "outbox_batch", "auto_outbox", "automatic_outbox", "live", "preflight", "normal", "default",
    "deliver", "delivery", "send", "send_batch", "commit", "apply", "real", "execute",
    "auto_send", "automatic_send", "batch_auto",
})
DRY_MODES = frozenset({
    "dry", "dry_run", "dry_plan", "dry_batch", "dry_auto", "dry_preflight",
    "plan", "preview", "simulate", "check", "noop", "no_op",
})
PHOTO_MODES = frozenset({"photo", "send_photo", "sendphoto", "image", "send_image", "direct_photo", "photo_direct"})
DOCUMENT_MODES = frozenset({
    "document", "direct_document", "send_document", "doc", "direct_doc", "direct", "file", "send_file",
    "direct_file", "document_direct", "send_doc", "direct_send",
})
OFFICE_PREFIX = {".docx": "word/", ".xlsx": "xl/", ".pptx": "ppt/"}
OFFICE = "application/vnd.openxmlformats-officedocument."
ODF = "application/vnd.oasis.opendocument."
COMPOUND_EXTS = (".tar.gz", ".tar.bz2", ".tar.xz")
TYPES = {
    ".png": ("png", "photo", "image/png"),
    ".jpg": ("jpeg", "photo", "image/jpeg"),
    ".jpeg": ("jpeg", "photo", "image/jpeg"),
    ".gif": ("gif", "photo", "image/gif"),
    ".webp": ("webp", "photo", "image/webp"),
    ".pdf": ("pdf", "document", "application/pdf"),
    ".zip": ("zip", "document", "application/zip"),
    ".docx": ("office", "document", OFFICE + "wordprocessingml.document"),
    ".xlsx": ("office", "document", OFFICE + "spreadsheetml.sheet"),
    ".pptx": ("office", "document", OFFICE + "presentationml.presentation"),
    ".odt": ("odf", "document", ODF + "text"),
    ".ods": ("odf", "document", ODF + "spreadsheet"),
    ".odp": ("odf", "document", ODF + "presentation"),
    ".tar": ("tar", "document", "application/x-tar"),
    ".tgz": ("targz", "document", "application/gzip"),
    ".tar.gz": ("targz", "document", "application/gzip"),
    ".gz": ("gzip", "document", "application/gzip"),
    ".tbz2": ("tarbz2", "document", "application/x-bzip2"),
    ".tar.bz2": ("tarbz2", "document", "application/x-bzip2"),
    ".bz2": ("bzip2", "document", "application/x-bzip2"),
    ".txz": ("tarxz", "document", "application/x-xz"),
    ".tar.xz": ("tarxz", "document", "application/x-xz"),
    ".xz": ("xz", "document", "application/x-xz"),
    ".txt": ("text", "document", "text/plain"),
    ".md": ("text", "document", "text/markdown"),
    ".csv": ("text", "document", "text/csv"),
    ".tsv": ("text", "document", "text/tab-separated-values"),
    ".log": ("text", "document", "text/plain"),
    ".yaml": ("text", "document", "text/yaml"),
    ".yml": ("text", "document", "text/yaml"),
    ".toml": ("text", "document", "application/toml"),
    ".jsonl": ("text", "document", "application/x-ndjson"),
    ".ndjson": ("text", "document", "application/x-ndjson"),
    ".ini": ("text", "document", "text/plain"),
    ".cfg": ("text", "document", "text/plain"),
    ".conf": ("text", "document", "text/plain"),
    ".sql": ("text", "document", "text/plain"),
    ".css": ("text", "document", "text/css"),
    ".diff": ("text", "document", "text/x-diff"),
    ".patch": ("text", "document", "text/x-diff"),
    ".rtf": ("text", "document", "application/rtf"),
    ".ics": ("text", "document", "text/calendar"),
    ".vcf": ("text", "document", "text/vcard"),
    ".rst": ("text", "document", "text/plain"),
    ".tex": ("text", "document", "text/plain"),
    ".json": ("json", "document", "application/json"),
    ".xml": ("xml", "document", "application/xml"),
    ".svg": ("xml", "document", "image/svg+xml"),
    ".html": ("xml", "document", "text/html"),
    ".htm": ("xml", "document", "text/html"),
}
CHANNELS = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}
COMMENT = re.compile(r"<!--(.*?)-->", re.DOTALL)
CDATA = re.compile(r"<!\[CDATA\[(.*?)\]\]>", re.DOTALL)
ATTR_SEQ = r"""(?:\s(?:[^<>'"]|'[^']*'|"[^"]*")*)?"""
TAG = re.compile(r"""<(?:[^<>'"]|'[^']*'|"[^"]*")*>""")
ATTR_VAL = re.compile(r"""=\s*(?:"([^"]*)"|'([^']*)')""")
RUN = re.compile(rf"<(?:[\w.-]+:)?t{ATTR_SEQ}(?<!/)>((?:[^<]|<!\[CDATA\[.*?\]\]>)*)</(?:[\w.-]+:)?t\s*>", re.IGNORECASE | re.DOTALL)
WT_RUN = re.compile(rf"<w:t{ATTR_SEQ}(?<!/)>((?:[^<]|<!\[CDATA\[.*?\]\]>)*)</w:t\s*>", re.IGNORECASE | re.DOTALL)
BETWEEN = re.compile(r">\s+<")
PDF_STREAM = re.compile(rb"stream\r?\n(.*?)\r?\n?endstream", re.DOTALL)
ID_HEX = re.compile(r"^[0-9a-f]{66}$")
SHA256_HEX = re.compile(r"^[0-9a-fA-F]{64}$")
REASON_RE = re.compile(r"^[A-Za-z0-9._:-]{1,100}$")
NORM_WORD = re.compile(r"[\s-]+")
FRAME_MOST = 16 * 1024 * 1024
ROOM_PAGES_MOST = 1024


class Stop(Exception):
    """The run ends here with this state and reason: nothing more is released."""

    def __init__(self, state, reason):
        super().__init__(reason)
        self.state, self.reason = state, reason


def answer(state, reason, refs=()):
    if state not in ("done", "refused", "waiting", "unknown"):
        state = "unknown"
    if not isinstance(reason, str) or not REASON_RE.match(reason):
        reason = "kit.fault"
    out_refs = list(refs) if state == "done" else []
    return {"state": state, "refs": out_refs, "reason": reason}


def encode_place(place):
    """Opaque JSON value copied unchanged as JSON after `--place`."""
    return json.dumps(place, allow_nan=False, separators=(",", ":"), ensure_ascii=False)


def no_constant(word):
    raise ValueError(f"{word} is no JSON value")


def strict_json(text):
    """JSON without NaN or Infinity; nesting too deep to read is no JSON either (never a fault of the run)."""
    try:
        return json.loads(text, parse_constant=no_constant)
    except RecursionError:
        raise ValueError("nested too deep to read") from None


def canonical(value):
    """One text for each JSON value: equal texts are equal values (true is not 1, 1.0 is not 1)."""
    return json.dumps(value, sort_keys=True, allow_nan=False, separators=(",", ":"), ensure_ascii=False)


def normalize_word(word):
    return NORM_WORD.sub("_", word.strip().lower())


def has_control_char(text):
    return any(ord(ch) < 32 or ord(ch) == 127 for ch in text)


def readable(data):
    """The bytes as text when they are UTF-8 (or BOM UTF-16) without a NUL, else None."""
    if data.startswith((b"\xff\xfe", b"\xfe\xff")):
        try:
            text = data.decode("utf-16")
        except UnicodeDecodeError:
            return None
        return None if "\x00" in text else text
    try:
        text = data.decode("utf-8-sig")
    except UnicodeDecodeError:
        return None
    return None if "\x00" in text else text


def as_text(data, units):
    """The bytes as text (see `readable`), or None. The scanner reads the whole text in UTF-8 too when that is not
    the bytes themselves (UTF-16, a byte order mark): a hit in the text is never hidden by its encoding."""
    text = readable(data)
    if text is not None:
        encoded = text.encode("utf-8")
        if encoded != data:
            units.append(encoded)
    return text


def extension_of(name):
    lower = name.lower()
    for ext in COMPOUND_EXTS:
        if lower.endswith(ext):
            return ext
    return os.path.splitext(lower)[1]


def dedup_units(units):
    seen, out = set(), []
    for unit in units:
        if unit and unit not in seen:
            seen.add(unit)
            out.append(unit)
    return out


def parse_fd_text(text):
    if isinstance(text, str) and text.isascii() and text.isdigit():
        return int(text)
    return None


class Tally:
    """What became of each file, as counts: the only words a reason says about files."""

    def __init__(self):
        self.planned = self.waiting = self.held = 0
        self.refused = {}

    def refuse(self, why):
        self.refused[why] = self.refused.get(why, 0) + 1

    def text(self):
        return (
            f"planned:{self.planned}:waiting:{self.waiting}"
            f":held:{self.held}:refused:{sum(self.refused.values())}"
        )


class Peer:
    """One inherited descriptor that speaks lines: a line out, a line back, each within WAIT_SECONDS."""

    def __init__(self, fd):
        self.fd, self.rest = fd, b""
        try:
            os.set_blocking(fd, False)
        except OSError:
            pass

    def ready(self, event, deadline):
        left = deadline - time.monotonic()
        if left <= 0:
            return False
        poll = select.poll()
        poll.register(self.fd, event)
        return bool(poll.poll(max(1, int(left * 1000))))

    def say(self, line):
        deadline, view = time.monotonic() + WAIT_SECONDS, memoryview(line)
        while view:
            try:
                view = view[os.write(self.fd, view):]
            except BlockingIOError:
                if not self.ready(select.POLLOUT, deadline):
                    return False
            except OSError:
                return False
        return True

    def hear(self):
        """The next whole UTF-8 line (its trailing newline/CR taken off), or None on EOF, fault or timeout."""
        deadline = time.monotonic() + WAIT_SECONDS
        while b"\n" not in self.rest:
            if len(self.rest) > LINE_MOST:
                return None
            try:
                more = os.read(self.fd, 65536)
            except BlockingIOError:
                if not self.ready(select.POLLIN, deadline):
                    return None
                continue
            except OSError:
                return None
            if not more:
                return None
            self.rest += more
        line, _, self.rest = self.rest.partition(b"\n")
        try:
            return line.rstrip(b"\r").decode("utf-8")
        except UnicodeDecodeError:
            return None


def inherited(fd):
    """The descriptor when it is an open inherited fd (not stdin 0 or stdout 1, not a dir/block dev), else None."""
    if not isinstance(fd, int) or isinstance(fd, bool) or fd < 2:
        return None
    try:
        mode = os.fstat(fd).st_mode
    except OSError:
        return None
    if stat.S_ISDIR(mode) or stat.S_ISBLK(mode):
        return None
    return fd


def close_fd_quietly(fd):
    """Closes an inherited peer descriptor so a sequential peer sees EOF; keeps fd 2 safe via /dev/null."""
    if fd is None:
        return
    if fd == 2:
        try:
            devnull = os.open(os.devnull, os.O_WRONLY)
            try:
                os.dup2(devnull, 2)
            finally:
                os.close(devnull)
            return
        except OSError:
            pass
    try:
        os.close(fd)
    except OSError:
        pass


class Scanner:
    def __init__(self, fd, revision):
        fd = inherited(fd)
        if fd is None:
            raise Stop("waiting", "scanner.unavailable")
        self.fd = fd
        self.closed = False
        self.peer, self.revision = Peer(fd), canonical(revision)

    def close(self):
        if not self.closed:
            self.closed = True
            close_fd_quietly(self.fd)

    def clean(self, data):
        line = json.dumps({"data": base64.b64encode(data).decode("ascii")}, separators=(",", ":")).encode() + b"\n"
        heard = self.peer.hear() if self.peer.say(line) else None
        if heard is None:
            raise Stop("waiting", "scanner.no_answer")
        try:
            got = strict_json(heard)
        except ValueError:
            got = None
        if not isinstance(got, dict) or got.get("verdict") not in ("clean", "hit") or "revision" not in got:
            raise Stop("waiting", "scanner.unreadable")
        if canonical(got["revision"]) != self.revision:
            raise Stop("waiting", "scanner.stale_revision")
        return got["verdict"] == "clean"

    def passes(self, found, tally):
        """Every unit of the file is scanned, a hit or not; one hit holds the file back."""
        verdicts = [self.clean(unit) for unit in found.units if unit]
        if all(verdicts):
            return True
        tally.held += 1
        return False


class Control:
    def __init__(self, text, source, revision, scanner_fd=None):
        fd = parse_fd_text(text)
        fd = inherited(fd) if fd is not None else None
        if fd is None or (scanner_fd is not None and fd == scanner_fd):
            raise Stop("refused", "control.unavailable")
        self.fd = fd
        self.closed = False
        self.peer, self.line, self.revision = Peer(fd), f"go {source}\n".encode("utf-8"), canonical(revision)
        self.released = False

    def close(self):
        if not self.closed:
            self.closed = True
            close_fd_quietly(self.fd)

    def go(self):
        """Returns when the peer answers the frame's revision; else the run stops, releasing nothing more."""
        state = "unknown" if self.released else "waiting"
        heard = self.peer.hear() if self.peer.say(self.line) else None
        if heard is None:
            raise Stop(state, "control.closed")
        if heard == "stop":
            raise Stop(state, "control.stop")
        try:
            got = canonical(strict_json(heard))
        except ValueError:
            raise Stop(state, "control.no_json")
        if got != self.revision:
            raise Stop(state, "control.revision_moved")
        self.released = True


def snapshot(folder, name, most):
    """The bytes of the regular file `name` of `folder`, read once through one descriptor whose device and inode match
    what lstat saw before and after reading; or the word of its refusal."""
    try:
        seen = os.stat(name, dir_fd=folder, follow_symlinks=False)
    except FileNotFoundError:
        return "gone"
    except (OSError, ValueError):
        return "unreadable"
    if stat.S_ISLNK(seen.st_mode):
        return "symlink"
    if stat.S_ISDIR(seen.st_mode):
        return "folder"
    if not stat.S_ISREG(seen.st_mode):
        return "special"
    if seen.st_size == 0:
        return "empty"
    if seen.st_size > most:
        return "too large"
    try:
        fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_NOCTTY | os.O_CLOEXEC, dir_fd=folder)
    except OSError as fault:
        return "swap" if fault.errno in (errno.ELOOP, errno.ENOENT) else "unreadable"
    try:
        opened = os.fstat(fd)
        if not stat.S_ISREG(opened.st_mode) or (opened.st_dev, opened.st_ino) != (seen.st_dev, seen.st_ino):
            return "swap"
        pieces, total = [], 0
        while piece := os.read(fd, 1 << 20):
            total += len(piece)
            if total > most:
                return "too large"
            pieces.append(piece)
        after = os.fstat(fd)
    except OSError:
        return "unreadable"
    finally:
        os.close(fd)
    data = b"".join(pieces)
    if (after.st_size, after.st_mtime_ns) != (opened.st_size, opened.st_mtime_ns) or len(data) != after.st_size:
        return "changed"
    try:
        after_dir = os.stat(name, dir_fd=folder, follow_symlinks=False)
    except OSError:
        return "swap"
    if not stat.S_ISREG(after_dir.st_mode) or (after_dir.st_dev, after_dir.st_ino) != (opened.st_dev, opened.st_ino):
        return "swap"
    return data or "empty"


def first_caption_line(text):
    if not text:
        return ""
    lines = text.splitlines()
    line = lines[0] if lines else ""
    return line if len(line) <= CAPTION_MOST else None


def caption_candidates(name):
    out = [name + CAPTION]
    stem, _ = os.path.splitext(name)
    if stem and stem != name:
        out.append(stem + CAPTION)
    lower = name.lower()
    for ext in COMPOUND_EXTS:
        if lower.endswith(ext) and len(name) > len(ext):
            base = name[:-len(ext)] + CAPTION
            if base not in out:
                out.append(base)
    return out


def caption_of(folder, name, fallback=""):
    """The first line of `<name>.caption` (or `<stem>.caption`) beside the file (else `fallback`), or None on
    refusal."""
    data = "gone"
    for candidate in caption_candidates(name):
        data = snapshot(folder, candidate, CAPTION_FILE_MOST)
        if data != "gone":
            break
    if data == "gone":
        return fallback
    if data == "empty":
        return ""
    text = None if isinstance(data, str) else readable(data)
    if text is None:
        return None
    return first_caption_line(text)


def sniffed(data):
    """What the bytes are, by their content alone."""
    if data.startswith(PNG):
        return "png"
    if data.startswith(b"\xff\xd8\xff"):
        return "jpeg"
    if data[:6] in (b"GIF87a", b"GIF89a"):
        return "gif"
    if data[:4] == b"RIFF" and data[8:12] == b"WEBP":
        return "webp"
    if data.startswith(b"%PDF-"):
        return "pdf"
    if data[:4] in ZIP:
        return "zip"
    if data.startswith(GZIP):
        return "gzip"
    if data.startswith(BZIP2):
        return "bzip2"
    if data.startswith(XZ):
        return "xz"
    if len(data) >= 262 and data[257:262] == b"ustar":
        return "tar"
    text = readable(data)
    if text is None:
        return "binary"
    return "xml" if text.lstrip().startswith("<") else "text"


def matches(form, sniff):
    if form in ("office", "odf"):
        return sniff == "zip"
    if form == "targz":
        return sniff == "gzip"
    if form == "tarbz2":
        return sniff == "bzip2"
    if form == "tarxz":
        return sniff == "xz"
    if form == "tar":
        return sniff in ("tar", "binary")
    if form == "json":
        return sniff == "text"
    if form == "text":
        return sniff in ("text", "xml")
    return form == sniff


def decode_xml_text(segment):
    """Unescapes XML entities outside CDATA while preserving CDATA bodies verbatim."""
    parts, pos = [], 0
    for match in CDATA.finditer(segment):
        if match.start() > pos:
            parts.append(html.unescape(segment[pos:match.start()]))
        parts.append(match.group(1))
        pos = match.end()
    if pos < len(segment):
        parts.append(html.unescape(segment[pos:]))
    return "".join(parts)


def xml_units(text, units, depth=0):
    """Joined text runs (`<w:t>`, `<a:t>`, `<t>`), unescaped attributes/comments/text, and flattened XML across
    nesting."""
    current = text
    for step in range(depth, NESTING_MOST + 1):
        if "&" in current:
            raw_unescaped = html.unescape(current)
            if raw_unescaped != current:
                units.append(raw_unescaped.encode("utf-8"))
        comments = [body for body in COMMENT.findall(current) if body]
        if comments:
            comment_blob = "\n".join(html.unescape(c) for c in comments)
            units.append(comment_blob.encode("utf-8"))
            if "<" in comment_blob and ">" in comment_blob and step < NESTING_MOST:
                xml_units(comment_blob, units, step + 1)
        no_comments = COMMENT.sub("", current)
        wt_runs = "".join(decode_xml_text(run) for run in WT_RUN.findall(no_comments))
        if wt_runs:
            units.append(wt_runs.encode("utf-8"))
        runs = "".join(decode_xml_text(run) for run in RUN.findall(no_comments))
        if runs:
            units.append(runs.encode("utf-8"))
        cleaned = CDATA.sub(r"\1", no_comments)
        unescaped = html.unescape(cleaned)
        if unescaped != cleaned:
            units.append(unescaped.encode("utf-8"))
        attrs = [html.unescape(a or b) for a, b in ATTR_VAL.findall(cleaned) if a or b]
        if attrs:
            attr_blob = "\n".join(attrs)
            units.append(attr_blob.encode("utf-8"))
            if "<" in attr_blob and ">" in attr_blob and step < NESTING_MOST:
                xml_units(attr_blob, units, step + 1)
        flat = html.unescape(TAG.sub("", cleaned))
        if flat != current:
            units.append(flat.encode("utf-8"))
        tight = html.unescape(TAG.sub("", BETWEEN.sub("><", cleaned)))
        if tight != flat and tight != current:
            units.append(tight.encode("utf-8"))
        if flat == current:
            break
        current = flat


def read_bounded(stream, budget):
    pieces = []
    while True:
        chunk = stream.read(min(1 << 16, budget[0] + 1))
        if not chunk:
            return b"".join(pieces)
        budget[0] -= len(chunk)
        if budget[0] < 0:
            return None
        pieces.append(chunk)


def decompress_bounded(data, kind, budget):
    try:
        if kind == "gzip":
            stream_ctx = gzip.GzipFile(fileobj=io.BytesIO(data))
        elif kind == "bzip2":
            stream_ctx = bz2.BZ2File(io.BytesIO(data))
        elif kind == "xz":
            stream_ctx = lzma.LZMAFile(io.BytesIO(data))
        else:
            return "archive unreadable"
        with stream_ctx as stream:
            out = read_bounded(stream, budget)
            return "archive too large" if out is None else out
    except (OSError, EOFError, ValueError, zlib.error, lzma.LZMAError):
        return "archive unreadable"


def pdf_stream_units(data, units, budget):
    for match in PDF_STREAM.finditer(data):
        raw = match.group(1)
        if not raw or len(raw) < 2:
            continue
        try:
            decomp = zlib.decompressobj()
            inflated = decomp.decompress(raw, budget[0] + 1)
            if not decomp.eof:
                continue
        except zlib.error:
            continue
        budget[0] -= len(inflated)
        if budget[0] < 0:
            return "archive too large"
        if inflated:
            units.append(inflated)
            text = as_text(inflated, units)
            if text is not None and "<" in text and ">" in text:
                xml_units(text, units)
    return None


def scan_member_body(body, depth, units, budget):
    units.append(body)
    text = as_text(body, units)
    if text is not None and "<" in text and ">" in text:
        xml_units(text, units)
    if body.startswith(PNG):
        chunks = png_chunks(body)
        if chunks is not None:
            why = png_text_units(chunks, units)
            if why:
                return why
    if body[:4] in ZIP:
        return archive_units(body, depth + 1, units, budget) if depth + 1 < NESTING_MOST else "archive too deep"
    for magic, comp in ((GZIP, "gzip"), (BZIP2, "bzip2"), (XZ, "xz")):
        if body.startswith(magic):
            if depth + 1 >= NESTING_MOST:
                return "archive too deep"
            inner = decompress_bounded(body, comp, budget)
            if isinstance(inner, str):
                return inner
            return scan_member_body(inner, depth + 1, units, budget)
    if len(body) >= 512 and body[257:262] == b"ustar":
        return tar_units(body, depth + 1, units, budget) if depth + 1 < NESTING_MOST else "archive too deep"
    return None


def tar_units(data, depth, units, budget):
    try:
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:") as archive:
            members = archive.getmembers()
            if len(members) > MEMBERS_MOST or sum(max(0, m.size) for m in members) > INFLATED_MOST:
                return "archive too large"
            for member in members:
                units.append(member.name.encode("utf-8", "surrogateescape"))
                if member.linkname:
                    units.append(member.linkname.encode("utf-8", "surrogateescape"))
                for key, value in (member.pax_headers or {}).items():
                    units.append(f"{key}={value}".encode("utf-8", "surrogateescape"))
                if not member.isfile():
                    continue
                extracted = archive.extractfile(member)
                if extracted is None:
                    continue
                with extracted:
                    body = read_bounded(extracted, budget)
                if body is None:
                    return "archive too large"
                why = scan_member_body(body, depth, units, budget)
                if isinstance(why, str):
                    return why
            return [m.name for m in members]
    except (tarfile.TarError, EOFError, OSError, ValueError):
        return "archive unreadable"


def archive_units(data, depth, units, budget=None):
    """Reads the archive's comment and each member's name, comment and bytes into `units` (and nested XML/archives)."""
    if budget is None:
        budget = [INFLATED_MOST]
    try:
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            members = archive.infolist()
            if len(members) > MEMBERS_MOST or sum(member.file_size for member in members) > INFLATED_MOST:
                return "archive too large"
            if any((member.flag_bits & 0x41) or member.compress_type == 99 for member in members):
                return "archive locked"
            units.append(archive.comment)
            if archive.comment:
                ctext = as_text(archive.comment, units)
                if ctext is not None and "<" in ctext and ">" in ctext:
                    xml_units(ctext, units)
            for member in members:
                units += [member.filename.encode("utf-8", "surrogateescape"), member.comment]
                if member.comment:
                    mtext = as_text(member.comment, units)
                    if mtext is not None and "<" in mtext and ">" in mtext:
                        xml_units(mtext, units)
                if member.is_dir() and member.file_size == 0 and member.compress_size == 0:
                    continue
                with archive.open(member) as stream:
                    body = read_bounded(stream, budget)
                if body is None:
                    return "archive too large"
                why = scan_member_body(body, depth, units, budget)
                if isinstance(why, str):
                    return why
            return [member.filename for member in members]
    except RuntimeError as fault:
        return "archive locked" if "encrypted" in str(fault).lower() else "archive unreadable"
    except (zipfile.BadZipFile, zipfile.LargeZipFile, NotImplementedError, EOFError, OSError, ValueError, zlib.error):
        return "archive unreadable"


def jpeg_size(data):
    at = 2
    while at + 2 <= len(data) and data[at] == 0xFF:
        marker = data[at + 1]
        if marker == 0xFF:
            at += 1
            continue
        if marker in (0xD9, 0xDA):
            break
        if marker in (0x01, 0xD8) or 0xD0 <= marker <= 0xD7:
            at += 2
            continue
        if at + 4 > len(data):
            return None
        seg_len = struct.unpack(">H", data[at + 2:at + 4])[0]
        if seg_len < 2 or at + 2 + seg_len > len(data):
            return None
        if 0xC0 <= marker <= 0xCF and marker not in (0xC4, 0xC8, 0xCC):
            if seg_len < 7 or at + 9 > len(data):
                return None
            height, width = struct.unpack(">HH", data[at + 5:at + 9])
            return width, height
        at += 2 + seg_len
    return None


def webp_size(data):
    chunk = data[12:16]
    if chunk == b"VP8X" and len(data) >= 30:
        return 1 + int.from_bytes(data[24:27], "little"), 1 + int.from_bytes(data[27:30], "little")
    if chunk == b"VP8L" and len(data) >= 25 and data[20] == 0x2F:
        bits = int.from_bytes(data[21:25], "little")
        return (bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1
    if chunk == b"VP8 " and len(data) >= 30 and data[23:26] == b"\x9d\x01\x2a":
        return int.from_bytes(data[26:28], "little") & 0x3FFF, int.from_bytes(data[28:30], "little") & 0x3FFF
    return None


def photo_size(data, form):
    """(width, height) of a photo, or None when its header does not read."""
    size = None
    if form == "png" and len(data) >= 24 and data[8:16] == b"\x00\x00\x00\x0dIHDR":
        size = struct.unpack(">II", data[16:24])
    elif form == "gif" and len(data) >= 10:
        size = struct.unpack("<HH", data[6:10])
    elif form == "jpeg":
        size = jpeg_size(data)
    elif form == "webp":
        size = webp_size(data)
    return size if size and size[0] > 0 and size[1] > 0 else None


def png_chunk(kind, body):
    return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)


def png_chunks(data):
    """Each chunk of a PNG as (kind, body), every CRC checked, up to IEND; None when it does not read."""
    chunks, at = [], len(PNG)
    while at + 12 <= len(data):
        (length,) = struct.unpack(">I", data[at:at + 4])
        end = at + 8 + length
        if end + 4 > len(data):
            return None
        kind, body = data[at + 4:at + 8], data[at + 8:end]
        if data[end:end + 4] != struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF):
            return None
        chunks.append((kind, body))
        if kind == b"IEND":
            return chunks
        at = end + 4
    return None


def png_text_units(chunks, units):
    """Decompress PNG zTXt/iTXt and inspect tEXt/uncompressed iTXt metadata chunks for scanning."""
    for kind, body in chunks:
        if kind == b"tEXt":
            sep = body.find(b"\x00")
            if sep >= 0:
                payload = body[sep + 1:]
                text = as_text(payload, units)
                if text is not None and "<" in text and ">" in text:
                    xml_units(text, units)
        elif kind == b"zTXt":
            sep = body.find(b"\x00")
            if sep < 0 or sep + 2 > len(body) or body[sep + 1] != 0:
                return "photo unreadable"
            try:
                decomp = zlib.decompressobj()
                inflated = decomp.decompress(body[sep + 2:], INFLATED_MOST + 1)
                if len(inflated) > INFLATED_MOST or not decomp.eof:
                    return "photo unreadable"
            except zlib.error:
                return "photo unreadable"
            units.append(body[:sep] + b"\x00" + inflated)
            text = as_text(inflated, units)
            if text is not None and "<" in text and ">" in text:
                xml_units(text, units)
        elif kind == b"iTXt":
            sep = body.find(b"\x00")
            if sep < 0 or sep + 3 > len(body) or body[sep + 1] not in (0, 1):
                return "photo unreadable"
            if body[sep + 1] == 1:
                if body[sep + 2] != 0:
                    return "photo unreadable"
                parts = body[sep + 3:].split(b"\x00", 2)
                if len(parts) != 3:
                    return "photo unreadable"
                try:
                    decomp = zlib.decompressobj()
                    inflated = decomp.decompress(parts[2], INFLATED_MOST + 1)
                    if len(inflated) > INFLATED_MOST or not decomp.eof:
                        return "photo unreadable"
                except zlib.error:
                    return "photo unreadable"
                units.append(body[:sep] + b"\x00" + inflated)
                text = as_text(inflated, units)
                if text is not None and "<" in text and ">" in text:
                    xml_units(text, units)
            else:
                parts = body[sep + 3:].split(b"\x00", 2)
                if len(parts) == 3:
                    text = as_text(parts[2], units)
                    if text is not None and "<" in text and ">" in text:
                        xml_units(text, units)
    return None


def unfiltered(kind, line, above, step):
    """One PNG row with its filter undone (`above`: the row over it, already undone), or None for an unknown filter."""
    if kind == 0:
        return line
    for i in range(len(line)):
        left = line[i - step] if i >= step else 0
        up = above[i]
        corner = above[i - step] if i >= step else 0
        if kind == 1:
            guess = left
        elif kind == 2:
            guess = up
        elif kind == 3:
            guess = (left + up) // 2
        elif kind == 4:
            p = left + up - corner
            near = (abs(p - left), abs(p - up), abs(p - corner))
            guess = left if near[0] <= near[1] and near[0] <= near[2] else up if near[1] <= near[2] else corner
        else:
            return None
        line[i] = (line[i] + guess) & 0xFF
    return line


def png_panels(chunks, panel_px):
    """A plain PNG (depth 8, not interlaced) cut into panels top-down, each a PNG of its own rows:
    [(top, height, bytes)]; None when the PNG is not one this cuts."""
    if not chunks or chunks[0][0] != b"IHDR" or len(chunks[0][1]) != 13:
        return None
    width, height, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", chunks[0][1])
    if depth != 8 or colour not in CHANNELS or interlace != 0:
        return None
    if width <= 0 or height <= 0 or width * height * CHANNELS[colour] > PIXELS_MOST:
        return None
    step, stride = CHANNELS[colour], width * CHANNELS[colour]
    expected = (stride + 1) * height
    try:
        decomp = zlib.decompressobj()
        raw = decomp.decompress(b"".join(body for kind, body in chunks if kind == b"IDAT"), expected + 1)
        if not decomp.eof or len(raw) != expected:
            return None
    except zlib.error:
        return None
    rows, above = [], bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        above = unfiltered(raw[start], bytearray(raw[start + 1:start + 1 + stride]), above, step)
        if above is None:
            return None
        rows.append(bytes(above))
    kept = b"".join(png_chunk(kind, body) for kind, body in chunks if kind in (b"PLTE", b"tRNS"))
    high = max(1, panel_px if height > panel_px else min(TALL * width, panel_px))
    panels = []
    for top in range(0, height, high):
        part = rows[top:top + high]
        header = struct.pack(">IIBBBBB", width, len(part), depth, colour, 0, 0, 0)
        body = zlib.compress(b"".join(b"\x00" + row for row in part), 6)
        png = PNG + png_chunk(b"IHDR", header) + kept + png_chunk(b"IDAT", body) + png_chunk(b"IEND", b"")
        panels.append((top, len(part), png))
    return panels


class Item:
    """One part of the plan: a whole file, or one panel of a photo, stored under `name` (a scanned name)."""

    def __init__(self, kind, panel, data, name, media, caption):
        self.kind, self.panel = kind, panel
        self.data, self.name, self.media, self.caption = data, name, media, caption

    def entry(self, policy_revision, pin, extra=None):
        """The delivery's entry: the pin (artifact, version, hash, bytes), then kind, caption, panel and the policy
        revision the scanner answered; a chunked part adds its chunks and whole digest."""
        row = {**pin, "kind": self.kind, "caption": self.caption, "panel": self.panel,
               "policy_revision": policy_revision}
        if extra:
            row.update(extra)
        return row


def chunk_name(name, index):
    return f"{name}.part-{index}"


def index_name(name):
    return f"{name}.chunks.json"


class Found:
    """One file whose snapshot reads: its bytes, how it goes, and every run of bytes the scanner reads for it."""

    def __init__(self, label, data, form, kind, media, caption):
        self.label, self.data, self.form, self.kind, self.media, self.caption = label, data, form, kind, media, caption
        self.panels, self.units = [], []

    def read(self, extension, budgets):
        """Fills the units and cuts a tall photo; the word of a refusal, or None."""
        units = [self.label.encode("utf-8"), self.caption.encode("utf-8"), self.data]
        if self.form == "json":
            text = as_text(self.data, units)
            if text is None:
                return "kind mismatch"
            try:
                rendered = json.dumps(strict_json(text), ensure_ascii=False)
            except (ValueError, RecursionError):
                return "kind mismatch"
            units.append(rendered.encode("utf-8"))
            if "<" in text and ">" in text:
                xml_units(text, units)
            if "<" in rendered and ">" in rendered:
                xml_units(rendered, units)
        elif self.form in ("xml", "text"):
            text = as_text(self.data, units)
            if text is None:
                return "kind mismatch"
            if self.form == "xml" or ("<" in text and ">" in text):
                xml_units(text, units)
        elif self.form == "pdf":
            why = pdf_stream_units(self.data, units, [INFLATED_MOST])
            if why:
                return why
        elif self.form in ("zip", "office", "odf"):
            names = archive_units(self.data, 0, units)
            if isinstance(names, str):
                return names
            if self.form == "office":
                prefix = OFFICE_PREFIX[extension]
                norm = [n.replace("\\", "/").lstrip("./").lower() for n in names]
                if not any(n.startswith(prefix) and n.endswith(".xml") for n in norm):
                    return "kind mismatch"
            elif self.form == "odf" and "content.xml" not in {n.replace("\\", "/").lstrip("./").lower() for n in names}:
                return "kind mismatch"
        elif self.form == "tar":
            names = tar_units(self.data, 0, units, [INFLATED_MOST])
            if isinstance(names, str):
                return names
        elif self.form in ("gzip", "targz", "bzip2", "tarbz2", "xz", "tarxz"):
            comp = {"gzip": "gzip", "targz": "gzip", "bzip2": "bzip2", "tarbz2": "bzip2", "xz": "xz", "tarxz": "xz"}[
                self.form
            ]
            budget = [INFLATED_MOST]
            inner = decompress_bounded(self.data, comp, budget)
            if isinstance(inner, str):
                return inner
            if self.form.startswith("tar"):
                names = tar_units(inner, 0, units, budget)
                if isinstance(names, str):
                    return names
            else:
                why = scan_member_body(inner, 0, units, budget)
                if isinstance(why, str):
                    return why
        if self.form in ("png", "jpeg", "gif", "webp"):
            size = photo_size(self.data, self.form)
            if size is None:
                return "photo unreadable"
            if self.form == "png":
                chunks = png_chunks(self.data)
                if chunks is None or not any(kind == b"IDAT" for kind, _ in chunks):
                    return "photo unreadable"
                why = png_text_units(chunks, units)
                if why:
                    return why
            else:
                chunks = None
            if self.kind == "photo":
                photo_most, panel_px = budgets["photo_bytes"], budgets["panel_px"]
                if len(self.data) > photo_most:
                    self.whole()
                elif size[1] > TALL * size[0] or (size[1] > panel_px and size[1] > size[0]):
                    self.panels = (png_panels(chunks, panel_px) if chunks is not None else None) or []
                    if (not self.panels or any(len(png) > photo_most for _, _, png in self.panels)
                            or any(size[0] + h > PHOTO_DIM_SUM_MOST for _, h, _ in self.panels)):
                        self.whole()
                    units += [png for _, _, png in self.panels]
                elif size[0] + size[1] > PHOTO_DIM_SUM_MOST or size[0] > PHOTO_WIDE_RATIO_MOST * size[1]:
                    self.whole()
        units += [name.encode("utf-8") for name in self.stored_names(budgets)]
        self.units = dedup_units(units)
        return None

    def whole(self):
        self.kind, self.panels = "document", []

    def panel_name(self, index):
        stem, extension = os.path.splitext(self.label)
        return f"{stem}.panel-{index}{extension}"

    def stored_names(self, budgets):
        """Every name a part of this file may be stored under (the file whole or its panels; a large one's chunks and
        their index): each is scanned with the file, so no stored name holds a hit."""
        parts = [(self.label, self.data)]
        parts += [(self.panel_name(at + 1), png) for at, (_, _, png) in enumerate(self.panels)]
        names = []
        for name, data in parts:
            names.append(name)
            if len(data) > budgets["chunk_threshold"]:
                count = -(-len(data) // budgets["chunk_bytes"])
                names += [chunk_name(name, index) for index in range(1, count + 1)] + [index_name(name)]
        return names

    def parts(self):
        if not self.panels:
            return [Item(self.kind, None, self.data, self.label, self.media, self.caption)]
        count = len(self.panels)
        return [Item("photo", {"index": at + 1, "count": count, "top": top, "height": height}, png,
                     self.panel_name(at + 1), "image/png", self.caption if at == 0 else "")
                for at, (top, height, png) in enumerate(self.panels)]


def one_file(folder, name, label, send, budgets, tally, direct=False, fallback_caption=""):
    """The file `name` of `folder` snapshotted and read, or None (its refusal counted)."""
    extension = extension_of(name)
    if send == "photo" and TYPES.get(extension, (None, None, None))[1] != "photo":
        if direct:
            raise Stop("refused", "input.not_photo")
        return tally.refuse("not a photo")
    data = snapshot(folder, name, budgets["outbox_bytes"])
    if isinstance(data, str):
        return tally.refuse(data)
    if extension not in TYPES:
        return tally.refuse("kind unknown")
    form, kind, media = TYPES[extension]
    if not matches(form, sniffed(data)):
        return tally.refuse("kind mismatch")
    caption = caption_of(folder, name, fallback_caption if direct else "")
    if caption is None:
        return tally.refuse("caption refused")
    found = Found(label, data, form, "document" if send == "document" else kind, media, caption)
    why = found.read(extension, budgets)
    return tally.refuse(why) if why else found


def validate_relative_name(name):
    if not isinstance(name, str) or not name or name.startswith("/") or "\\" in name or has_control_char(name):
        raise Stop("refused", "input.invalid_name")
    parts = name.split("/")
    if any(part in ("", ".", "..") for part in parts):
        raise Stop("refused", "input.invalid_name")
    if parts[-1].startswith(".") or parts[-1].lower().endswith(CAPTION):
        raise Stop("refused", "input.not_item")
    return parts


def walk(root, name):
    """(the folder that holds the named file, opened under the root without following a link, its last part)."""
    parts = validate_relative_name(name)
    folder = os.dup(root)
    try:
        for part in parts[:-1]:
            inner = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=folder)
            os.close(folder)
            folder = inner
    except OSError:
        os.close(folder)
        raise Stop("refused", "root.folder_unreadable")
    return folder, parts[-1]


def gathered(root, send, names, budgets, tally, fallback_caption=""):
    """Every candidate file in name order (or the named relative file(s)), snapshotted and read."""
    if names is not None:
        found = []
        direct = len(names) == 1
        for name in sorted(set(names)):
            folder, last = walk(root, name)
            try:
                got = one_file(folder, last, name, send, budgets, tally, direct=direct,
                               fallback_caption=fallback_caption)
            finally:
                os.close(folder)
            if got:
                found.append(got)
        return found
    try:
        entries = sorted(os.listdir(root))
    except OSError:
        raise Stop("refused", "root.unreadable")
    found = []
    for entry in entries:
        if entry.startswith(".") or entry.lower().endswith(CAPTION):
            continue
        try:
            entry.encode("utf-8")
        except UnicodeEncodeError:
            tally.refuse("name unreadable")
            continue
        if has_control_char(entry):
            tally.refuse("name unreadable")
            continue
        got = one_file(root, entry, entry, send, budgets, tally, direct=False)
        if got:
            found.append(got)
    return found


def planned(found, send, limit, tally):
    """The items in order: each file's parts, top-down; an automatic batch takes files while they fit in `limit`."""
    items = []
    if send in ("photo", "document"):
        for each in found:
            items += each.parts()
    else:
        left = limit
        for at, each in enumerate(found):
            if len(each.panels) > max(limit, 1):
                each.whole()
            parts = each.parts()
            if len(parts) > left:
                tally.waiting = len(found) - at
                break
            items += parts
            left -= len(parts)
    tally.planned = len(items)
    return items


def file_id(file):
    """The stored file's id exactly as `artifacts.upload` answers it (string id or RowKey), or None."""
    if isinstance(file, str) and file and not has_control_char(file):
        if ID_HEX.match(file) and file.startswith("00"):
            return None
        return file
    if (
        isinstance(file, dict)
        and file.get("table") == "memory.entity"
        and isinstance(file.get("key"), list)
        and all(isinstance(b, int) and not isinstance(b, bool) and 0 <= b < 256 for b in file["key"])
    ):
        return {"table": "memory.entity", "key": list(file["key"])}
    return None


def blob_hash(value):
    """The storage hash of a version's bytes copied unchanged (32 numbers or non-empty string), or None."""
    if isinstance(value, list) and len(value) == 32 and all(
        isinstance(b, int) and not isinstance(b, bool) and 0 <= b < 256 for b in value
    ):
        return list(value)
    if isinstance(value, str) and value and not has_control_char(value):
        return value
    return None


def safe_upload_name(name):
    raw = name.encode("utf-8")
    if len(raw) <= UPLOAD_NAME_MOST:
        return name
    base = os.path.basename(name)
    if len(base.encode("utf-8")) <= UPLOAD_NAME_MOST:
        return base
    return raw[:UPLOAD_NAME_MOST].decode("utf-8", "ignore") or "item"


def ready_to_store(environment):
    """The linked program by its absolute path (run directly, never searched on PATH), the door, and the lead's key
    folder that proves each call: all there before anything runs, or the run is refused."""
    program = environment["ONEIRON_PROGRAM"]
    if not os.path.isabs(program) or not os.path.isfile(program) or not os.access(program, os.X_OK):
        raise Stop("refused", "store.invalid_program")
    if not environment["ONEIRON_DOOR"]:
        raise Stop("refused", "store.missing_door")
    if not environment["ONEIRON_AS"]:
        raise Stop("refused", "store.missing_as")


def program_call(environment, place, verb, args, fail_state, run_fail_reason, refuse_reason, wrong_place_reason):
    """Calls `verb` at `place` through ONEIRON_PROGRAM --as ONEIRON_AS with ONEIRON_DOOR alone in env."""
    ready_to_store(environment)
    call = [
        environment["ONEIRON_PROGRAM"],
        "--as",
        environment["ONEIRON_AS"],
        "call",
        verb,
        "--place",
        encode_place(place),
        "--args-stdin",
    ]
    payload = json.dumps(args, allow_nan=False, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    try:
        done = subprocess.run(
            call,
            input=payload,
            capture_output=True,
            env={"ONEIRON_DOOR": environment["ONEIRON_DOOR"]},
            timeout=STORE_SECONDS,
            close_fds=True,
        )
    except (OSError, subprocess.SubprocessError):
        raise Stop(fail_state, run_fail_reason)
    try:
        got = strict_json(done.stdout.decode("utf-8"))
    except (UnicodeDecodeError, ValueError):
        got = None
    if done.returncode != 0 or not isinstance(got, dict) or got.get("answer") != "done" or "output" not in got:
        raise Stop(fail_state, refuse_reason)
    receipt = got.get("receipt")
    if (
        isinstance(receipt, dict)
        and "place" in receipt
        and canonical(receipt["place"]).lower() != canonical(place).lower()
    ):
        raise Stop(fail_state, wrong_place_reason)
    return got["output"]


def verify_turn(environment, frame):
    """Reads `frame.room` at `frame.place` via `talk.read.room`, verifying `input.turn` is a Complete turn of
    `frame.lead` in `frame.room` whose parts' UTF-8 text joined with no separator hashes to `input.digest`."""
    given = frame["input"]
    turn_id = given["turn"]
    digest = given["digest"]
    if not isinstance(turn_id, str) or not turn_id:
        raise Stop("refused", "input.invalid_turn")
    if not isinstance(digest, str) or not SHA256_HEX.match(digest):
        raise Stop("refused", "input.invalid_digest")
    after = None
    seen_cursors = set()
    found = None
    for _ in range(ROOM_PAGES_MOST):
        out = program_call(
            environment,
            frame["place"],
            "talk.read.room",
            {"room": frame["room"], "after": after, "rows": None},
            fail_state="refused",
            run_fail_reason="turn.read_failed",
            refuse_reason="turn.read_failed",
            wrong_place_reason="turn.wrong_place",
        )
        if not isinstance(out, dict) or not isinstance(out.get("turns"), list):
            raise Stop("refused", "turn.unreadable")
        for entry in out["turns"]:
            if isinstance(entry, dict) and entry.get("turn") == turn_id:
                found = entry
                break
        if found is not None:
            break
        nxt = out.get("next_after")
        if nxt is None:
            break
        cursor_key = canonical(nxt)
        if cursor_key in seen_cursors:
            break
        seen_cursors.add(cursor_key)
        after = nxt
    if found is None:
        raise Stop("refused", "turn.not_found")
    row = found.get("row")
    if not isinstance(row, dict):
        raise Stop("refused", "turn.unreadable")
    if row.get("room") != frame["room"]:
        raise Stop("refused", "turn.wrong_room")
    if row.get("author") != frame["lead"]:
        raise Stop("refused", "turn.wrong_author")
    if found.get("end") != "Complete":
        raise Stop("refused", "turn.incomplete")
    messages = found.get("messages")
    if not isinstance(messages, list):
        raise Stop("refused", "turn.unreadable")
    texts = []
    for msg in messages:
        if not isinstance(msg, dict) or not isinstance(msg.get("text"), str):
            raise Stop("refused", "turn.unreadable")
        texts.append(msg["text"])
    joined = "".join(texts)
    actual_digest = hashlib.sha256(joined.encode("utf-8")).hexdigest()
    if digest.lower() != actual_digest:
        raise Stop("refused", "turn.digest_mismatch")
    return joined


def store(environment, place, name, media, data):
    """One private artifact of `data`, uploaded at `place` through the linked program and proved by the key folder
    ONEIRON_AS names (`--as`; the child's environment is the door alone): its pin."""
    upload = {"file": None, "name": safe_upload_name(name), "media_type": media, "bytes": list(data),
              "fork_from": None, "made_from": None}
    out = program_call(
        environment,
        place,
        "artifacts.upload",
        upload,
        fail_state="unknown",
        run_fail_reason="store.program_failed",
        refuse_reason="store.refused",
        wrong_place_reason="store.wrong_place",
    )
    if not isinstance(out, dict):
        raise Stop("unknown", "store.invalid_pin")
    version = out.get("version")
    pin = {"artifact": file_id(out.get("file")), "version": version, "hash": blob_hash(out.get("hash")),
           "bytes": out.get("bytes")}
    if (pin["artifact"] is None or not isinstance(version, int) or isinstance(version, bool) or version < 1
            or pin["hash"] is None):
        raise Stop("unknown", "store.invalid_pin")
    if type(pin["bytes"]) is not int or pin["bytes"] != len(data):
        raise Stop("unknown", "store.bytes_mismatch")
    return pin


def looks_like_host_path(value):
    if not isinstance(value, str):
        return False
    if value.startswith(("/", "~/", "file://")) or "\\" in value:
        return True
    parts = value.split("/")
    return ".." in parts


def check_input_host_paths(given):
    for key, val in given.items():
        if key in FORBIDDEN_INPUT:
            raise Stop("refused", "input.host_path")
        if key in ALLOWED_NONPATH_INPUT or key in SINGLE_NAME_KEYS or key in MULTI_NAME_KEYS:
            continue
        if looks_like_host_path(val) or (isinstance(val, list) and any(looks_like_host_path(x) for x in val)):
            raise Stop("refused", "input.host_path")


def read_frame(raw):
    try:
        frame = strict_json(raw.decode("utf-8"))
    except (UnicodeDecodeError, ValueError):
        raise Stop("refused", "frame.not_json")
    if not isinstance(frame, dict) or any(key not in frame for key in FRAME):
        raise Stop("refused", "frame.missing_field")
    for key in ("vault", "room", "lead", "phase", "source"):
        if not isinstance(frame[key], str) or not frame[key]:
            raise Stop("refused", "frame.invalid_field")
    if normalize_word(frame["phase"]) == "before":
        raise Stop("refused", "phase.before")
    if any(c in frame["source"] for c in "\r\n\x00"):
        raise Stop("refused", "frame.invalid_source")
    try:
        json.dumps(frame, ensure_ascii=False).encode("utf-8")
    except (UnicodeEncodeError, RecursionError):
        raise Stop("refused", "frame.not_utf8")
    if frame["revision"] is None or frame["place"] is None or not isinstance(frame["settings"], dict):
        raise Stop("refused", "frame.invalid_field")
    given = frame["input"]
    if not isinstance(given, dict):
        raise Stop("refused", "frame.invalid_input")
    check_input_host_paths(given)
    status = given.get("status")
    if not isinstance(status, str) or not status:
        raise Stop("refused", "input.invalid_status")
    return frame


def positive_budget(phone, key, scale, allow_zero=False):
    val = phone[key]
    if isinstance(val, bool) or not isinstance(val, (int, float)):
        raise Stop("refused", "settings.invalid")
    if (val < 0) if allow_zero else (val <= 0):
        raise Stop("refused", "settings.invalid")
    return int(val * scale)


def read_phone(settings):
    phone = settings.get("phone")
    if not isinstance(phone, dict) or phone.get("policy_revision") is None or "outbox_items" not in phone:
        raise Stop("refused", "settings.invalid")
    pr = phone["policy_revision"]
    if isinstance(pr, bool) or (isinstance(pr, str) and not pr.strip()):
        raise Stop("refused", "settings.invalid")
    items = phone["outbox_items"]
    if not isinstance(items, int) or isinstance(items, bool) or items < 0:
        raise Stop("refused", "settings.invalid")
    if "outbox_bytes" in phone and phone["outbox_bytes"] is not None:
        outbox_bytes = min(positive_budget(phone, "outbox_bytes", 1), FILE_CEILING_MOST)
    elif "outbox_mib" in phone and phone["outbox_mib"] is not None:
        outbox_bytes = min(positive_budget(phone, "outbox_mib", 1024 * 1024), FILE_CEILING_MOST)
    else:
        outbox_bytes = FILE_DEFAULT_MOST
    if "photo_bytes" in phone and phone["photo_bytes"] is not None:
        photo_bytes = positive_budget(phone, "photo_bytes", 1, allow_zero=True)
    elif "photo_mib" in phone and phone["photo_mib"] is not None:
        photo_bytes = positive_budget(phone, "photo_mib", 1024 * 1024, allow_zero=True)
    else:
        photo_bytes = PHOTO_DEFAULT_MOST
    if "panel_px" in phone and phone["panel_px"] is not None:
        panel_px = positive_budget(phone, "panel_px", 1)
    else:
        panel_px = PANEL_DEFAULT_PX
    if "chunk_bytes" in phone and phone["chunk_bytes"] is not None:
        chunk_bytes = min(positive_budget(phone, "chunk_bytes", 1), CHUNK_THRESHOLD)
        chunk_threshold = chunk_bytes
    else:
        chunk_bytes = CHUNK_SIZE
        chunk_threshold = CHUNK_THRESHOLD
    budgets = {
        "outbox_bytes": outbox_bytes,
        "photo_bytes": photo_bytes,
        "panel_px": panel_px,
        "chunk_bytes": chunk_bytes,
        "chunk_threshold": chunk_threshold,
    }
    return phone, budgets


def classify_mode_word(word):
    if not isinstance(word, str):
        return None
    w = normalize_word(word)
    if w in BATCH_MODES:
        return "batch", False
    if w in DRY_MODES:
        return "batch", True
    if w in PHOTO_MODES:
        return "photo", False
    if w in DOCUMENT_MODES:
        return "document", False
    return None


def collect_names(mapping, names):
    for key in SINGLE_NAME_KEYS:
        if key in mapping and mapping[key] is not None:
            if not isinstance(mapping[key], str):
                raise Stop("refused", "input.invalid_name")
            names = (names or []) + [mapping[key]]
    for key in MULTI_NAME_KEYS:
        if key in mapping and mapping[key] is not None:
            if not isinstance(mapping[key], list) or not all(isinstance(x, str) for x in mapping[key]):
                raise Stop("refused", "input.invalid_name")
            names = (names or []) + list(mapping[key])
    return names


def read_dry_flags(mapping, dry):
    for key in DRY_FLAG_KEYS:
        if key in mapping and mapping[key] is not None:
            if not isinstance(mapping[key], bool):
                raise Stop("refused", "input.invalid_mode")
            dry = dry or mapping[key]
    return dry


def read_mode(given):
    """("batch" | "photo" | "document", dry: bool, relative names list or None)."""
    mode, names = given["mode"], None
    if isinstance(mode, str):
        parsed = classify_mode_word(mode)
        if parsed is None:
            raise Stop("refused", "input.invalid_mode")
        send, dry = parsed
    elif isinstance(mode, dict):
        if any(key in FORBIDDEN_INPUT for key in mode):
            raise Stop("refused", "input.host_path")
        kind_key = next((k for k in MODE_KIND_KEYS if k in mode), None)
        if kind_key is not None:
            parsed = classify_mode_word(mode[kind_key])
            if parsed is None:
                raise Stop("refused", "input.invalid_mode")
            send, dry = parsed
            dry = read_dry_flags(mode, dry)
            names = collect_names(mode, names)
        else:
            non_dry = {k: v for k, v in mode.items() if k not in DRY_FLAG_KEYS}
            if not non_dry and len(mode) == 1:
                ((key, val),) = mode.items()
                if not isinstance(val, bool):
                    raise Stop("refused", "input.invalid_mode")
                send, dry = "batch", val
            elif len(non_dry) == 1:
                ((key, val),) = non_dry.items()
                parsed = classify_mode_word(key)
                if parsed is None:
                    raise Stop("refused", "input.invalid_mode")
                send, dry = parsed
                dry = read_dry_flags(mode, dry)
                if val is True or val is None:
                    pass
                elif isinstance(val, str):
                    names = [val]
                elif isinstance(val, list) and all(isinstance(x, str) for x in val):
                    names = list(val)
                else:
                    raise Stop("refused", "input.invalid_mode")
            else:
                raise Stop("refused", "input.invalid_mode")
    else:
        raise Stop("refused", "input.invalid_mode")
    dry = read_dry_flags(given, dry)
    names = collect_names(given, names)
    if names is not None:
        for name in names:
            validate_relative_name(name)
        if send == "photo" and len(names) == 1:
            if TYPES.get(extension_of(names[0]), (None, None, None))[1] != "photo":
                raise Stop("refused", "input.not_photo")
    return send, dry, names


def read_profile(path):
    if not path:
        raise Stop("refused", "profile.missing")
    try:
        with open(path, "rb") as file:
            if not stat.S_ISREG(os.fstat(file.fileno()).st_mode):
                raise Stop("refused", "profile.invalid")
            profile = strict_json(file.read(1 << 20).decode("utf-8"))
    except (OSError, UnicodeDecodeError, ValueError):
        raise Stop("refused", "profile.unreadable")
    if not isinstance(profile, dict) or not isinstance(profile.get("outbox_root"), str):
        raise Stop("refused", "profile.invalid")
    if profile.get("transfer_place") is None:
        raise Stop("refused", "profile.invalid")
    return profile


def open_root(path):
    if not os.path.isabs(path) or "\x00" in path:
        raise Stop("refused", "root.invalid")
    clean = path.rstrip("/") or "/"
    try:
        return os.open(clean, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
    except OSError:
        raise Stop("refused", "root.unreadable")


def release_item(control, environment, place, item, policy_revision, budgets):
    """One part stored after the peer's go, and its entry. A large part goes as chunks, each after a go, then their
    index (the chunks' pins, the whole's size, SHA-256 digest and media type) after one more: the entry's pin is the
    index's own, so every pin reads back as itself, and the entry carries the chunks and the whole digest too."""
    if len(item.data) <= budgets["chunk_threshold"]:
        control.go()
        return item.entry(policy_revision, store(environment, place, item.name, item.media, item.data))
    step, chunks = budgets["chunk_bytes"], []
    for index, offset in enumerate(range(0, len(item.data), step), start=1):
        control.go()
        chunk = item.data[offset:offset + step]
        chunks.append(store(environment, place, chunk_name(item.name, index), "application/octet-stream", chunk))
    whole = {"chunks": chunks, "whole_bytes": len(item.data), "whole_digest": hashlib.sha256(item.data).hexdigest(),
             "digest_alg": "sha256"}
    listed = json.dumps({**whole, "media_type": item.media}, separators=(",", ":")).encode("utf-8")
    control.go()
    pin = store(environment, place, index_name(item.name), "application/json", listed)
    return item.entry(policy_revision, pin, whole)


def release(frame, phone, budgets, environment, place, items, scanner_fd):
    """Each item (or chunk), then the delivery, stored after the control peer's go: the delivery's pin."""
    ready_to_store(environment)
    control = Control(environment["ONEIRON_CONTROL_FD"], frame["source"], frame["revision"], scanner_fd)
    try:
        files = [release_item(control, environment, place, item, phone["policy_revision"], budgets) for item in items]
        given = frame["input"]
        delivery = {"binding": given["binding"], "room": frame["room"], "lead": frame["lead"], "turn": given["turn"],
                    "request": given["request"], "digest": given["digest"], "files": files}
        control.go()
    finally:
        control.close()
    return store(environment, place, *DELIVERY, json.dumps(delivery, ensure_ascii=False).encode("utf-8"))


def preflight(raw):
    try:
        frame = read_frame(raw)
        given = frame["input"]
        if normalize_word(given["status"]) not in SUCCESS_STATUSES:
            return answer("refused", "turn.not_success")
        if any(key not in given for key in INPUT):
            raise Stop("refused", "input.missing_field")
        turn = given["turn"]
        if not isinstance(turn, str) or not turn:
            raise Stop("refused", "input.invalid_turn")
        digest = given["digest"]
        if not isinstance(digest, str) or not SHA256_HEX.match(digest):
            raise Stop("refused", "input.invalid_digest")
        fallback_caption = ""
        if "caption" in given and given["caption"] is not None:
            if not isinstance(given["caption"], str):
                raise Stop("refused", "input.invalid_caption")
            fallback_caption = first_caption_line(given["caption"])
            if fallback_caption is None:
                raise Stop("refused", "input.invalid_caption")
        phone, budgets = read_phone(frame["settings"])
        send, dry, names = read_mode(frame["input"])
        environment = {key: os.environ.get(key, "") for key in ENVIRONMENT}
        profile = read_profile(environment["ONEIRON_KIT_PROFILE"])
        control_fd = parse_fd_text(environment["ONEIRON_CONTROL_FD"])
        profile_scanner = profile.get("scanner_fd")
        if (control_fd is not None and isinstance(profile_scanner, int) and not isinstance(profile_scanner, bool)
                and control_fd == profile_scanner):
            raise Stop("refused", "control.shared_fd")
        ready_to_store(environment)
        root = open_root(profile["outbox_root"])
        tally = Tally()
        try:
            turn_text = verify_turn(environment, frame)
            found = gathered(root, send, names, budgets, tally, fallback_caption=fallback_caption)
        finally:
            os.close(root)
        scanner = Scanner(profile_scanner, phone["policy_revision"])
        scanner_fd = scanner.fd
        try:
            if turn_text and not scanner.clean(turn_text.encode("utf-8")):
                raise Stop("refused", "turn.held")
            if found:
                found = [each for each in found if scanner.passes(each, tally)]
        finally:
            scanner.close()
        items = planned(found, send, phone["outbox_items"], tally)
        if dry:
            return answer("waiting", "dry:" + tally.text())
        if not items:
            if tally.waiting:
                return answer("waiting", tally.text())
            if names is not None:
                if tally.held:
                    return answer("waiting", "held:" + tally.text())
                if tally.refused:
                    return answer("refused", tally.text())
            return answer("waiting", tally.text())
        pin = release(frame, phone, budgets, environment, profile["transfer_place"], items, scanner_fd)
        return answer("done", tally.text(), [pin])
    except Stop as stop:
        return answer(stop.state, stop.reason)


def stderr_is_safe():
    if os.environ.get("ONEIRON_CONTROL_FD") == "2":
        return False
    profile_path = os.environ.get("ONEIRON_KIT_PROFILE", "")
    if profile_path:
        try:
            with open(profile_path, "rb") as file:
                profile = json.loads(file.read(1 << 20).decode("utf-8"))
            if isinstance(profile, dict) and profile.get("scanner_fd") == 2:
                return False
        except Exception:
            pass
    return True


def read_stdin_frame():
    buf = bytearray()
    fd = sys.stdin.buffer.fileno()
    while True:
        chunk = os.read(fd, 65536)
        if not chunk:
            return bytes(buf)
        buf.extend(chunk)
        if len(buf) > FRAME_MOST:
            return b""
        if buf.rstrip().endswith(b"}"):
            try:
                strict_json(buf.decode("utf-8"))
                return bytes(buf)
            except (UnicodeDecodeError, ValueError):
                pass


def main(argv):
    if argv != ["preflight"]:
        if stderr_is_safe():
            sys.stderr.write("usage: python3 -I tools/house/kit/outbox.py preflight < frame\n")
        return 2
    try:
        reply = preflight(read_stdin_frame())
    except Exception as fault:  # the kind of the fault alone: no word of a file or the frame is echoed
        if stderr_is_safe():
            sys.stderr.write(f"outbox: kit fault: {type(fault).__name__}\n")
        reply = answer("unknown", "kit.fault")
    sys.stdout.write(json.dumps(reply, ensure_ascii=False) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

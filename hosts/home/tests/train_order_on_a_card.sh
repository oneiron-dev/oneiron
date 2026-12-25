#!/usr/bin/env bash
# Two training orders on a machine with a graphics card, one that names the card and one that names none: which card
# each unit saw, what each run's report says it ran on, and what the unit costs the program that runs in it.
#
#   sudo hosts/home/tests/train_order_on_a_card.sh <card> [<command> [<word>...]]
#
# <card>     one of this machine's NVIDIA cards, as the driver's own tool has it: its id (`nvidia-smi -L` prints it,
#            GPU-...), or its name where only one card has that name ("NVIDIA GeForce RTX 4090").
# <command>  what is timed. It works on the one card it can see, and the last word it prints is the seconds that took,
#            by its own clock. With none it is `python3 -I -B scripts/copy_on_the_card.py`, a program of this script's
#            own (below): it copies 1 TiB inside the card's memory, through the driver's library libcuda.so.1.
#
# It makes a vault and serves it with the program `oneiron`. There a lead starts two runs by `train.start` and a carrier
# places their orders, as in a company. Each runs in a unit that this machine's own service manager makes, and the unit
# with the card runs the command five times. This script runs the same files five times by hand: under the same account,
# in a folder on the same disk, with nothing walled. One run by hand comes first and is not counted, for a card that has
# done nothing is slower. Three are counted before the unit's five and two after them, so that a card that grows warm
# slows both alike. Nothing else should use the card meanwhile.
#
# It prints one JSON object:
#   base           the machine's read-only base (`oneiron unit-base`), each entry with `path` and `needed_by`
#   planted        the random folder created under `/` before launch (with a world-r/w file and listening socket),
#                  removed afterwards
#   card           the card that was named: `id`, `name`
#   command        `words`; `program`, where this machine has it; `says`, what its last run by hand printed before its
#                  span
#   named_the_card, named_no_card
#                  one for each order. `saw`: the cards its unit could open or was told of, by their ids. `report`: what
#                  `train.read` says the run ran on (the card and its driver, the kernel, the tool its request names).
#                  Both hold `view`: the unit's walk from `/` judged strictly against the printed `named` list alone
#                  (`outside_count` must be 0, `empty_private` empty, and `planted` unseen), and `host_acts`: the
#                  unit's service, its host recorder and cutoff acts (every host act exited 0; unknown recorder exit
#                  counts as dead), and `<unit>.release` (66 lowercase hex matching the end's release id).
#                  `named_the_card` also holds `sockets`: `mounts` walked inside the unit, `seen` socket files in its
#                  view, and `reachable` host sockets where AF_UNIX `connect()` answered (must be empty)
#   seconds        the command's own spans: `in_the_unit`, `by_hand`, five of each
#   ratio          the sum of the first by the sum of the second; null when the command did not run in the unit
#   failed         what did not hold, in words
# Exit 0: `failed` is empty. Exit 1: it is not, for the unit that named no card saw one; or the unit that named the card
# did not see that card alone; or a report does not name the card its unit was given; or either unit saw any path
# outside its printed named list or saw the planted folder, file or socket; or the card unit connected to any host
# socket; or a host act (recorder, ExecStopPost, cutoff) failed or its exit was unknown; or `<unit>.release` was
# missing, malformed or did not match the end's release id; or a command failed in its unit; or the card command's
# five runs took over 1 per cent longer than by hand.
# Exit 2: this did not run to its end; why stands on the standard error, and there is no object.
#
# It needs root; systemd, as hosts/job-unit/README.md says; python3, 3.9 or newer; nvidia-smi; and a folder /home on a
# disk of this machine. The program is this tree's `oneiron`, a release build (tools/m1/trees_program.sh): the account
# that called sudo builds it, offline, for the toolchain and the folder that cargo builds in are its own.
# A unit starts from an empty read-only root and sees only its order, its device/kernel views, and the machine's base
# (`oneiron unit-base`). So the command and all it uses must stand in the machine base or the order; `base`, `command`
# and the reports say what that was. These variables change the rest:
#   ONEIRON_PROGRAM  the program, when it is not this tree's; the run says which it is
#   JOB_ACCOUNT      the account the units run under (nobody); it must be let open the card
#   JOB_MEMORY_MIB   the memory of a unit (half of this machine's)
#   JOB_SECONDS      the longest that five runs may take (600)
#
# It reaches no network and spends nothing. The vault, the units and their files are taken away at the end, also when it
# is stopped before; lines in the system's own log stay.
set -uo pipefail
umask 022

cannot() { echo "train_order_on_a_card.sh: $*" >&2; exit 2; }

[ $# -ge 1 ] || cannot "usage: sudo $0 <card> [<command> [<word>...]]"
export CARD=$1
shift
[ $# -ge 1 ] || set -- python3 -I -B scripts/copy_on_the_card.py
TREE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd) || cannot "it runs from its place in the tree"
JOB_ACCOUNT=${JOB_ACCOUNT:-nobody}
JOB_MEMORY_MIB=${JOB_MEMORY_MIB:-$(awk '/^MemTotal:/ { print int($2 / 2048) }' /proc/meminfo)}
JOB_SECONDS=${JOB_SECONDS:-600}
export TREE JOB_ACCOUNT JOB_MEMORY_MIB JOB_SECONDS

[ "$(id -u)" = 0 ] || cannot "only root may make a unit that runs under another account"
[ -d /run/systemd/system ] || cannot "systemd does not run this machine"
for tool in nvidia-smi python3 systemctl systemd-run busctl getent mount; do
  command -v "$tool" > /dev/null || cannot "this machine has no $tool"
done
getent passwd "$JOB_ACCOUNT" > /dev/null || cannot "this machine has no account $JOB_ACCOUNT: name one in JOB_ACCOUNT"
builder=()
[ -n "${ONEIRON_PROGRAM:-}" ] || [ -z "${SUDO_USER:-}" ] || builder=(sudo -u "$SUDO_USER" -H)
PROGRAM=$("${builder[@]}" bash -c '. "$0" && if CARGO_NET_OFFLINE=true trees_program ONEIRON_PROGRAM oneiron release
  then echo "$ONEIRON_PROGRAM"; else echo "$WHY" >&2; exit 1; fi' "$TREE/tools/m1/trees_program.sh") \
  || cannot "no program: build it, or name one in ONEIRON_PROGRAM"
[ -x "$PROGRAM" ] || cannot "no program at $PROGRAM: build it, or name one in ONEIRON_PROGRAM"
export PROGRAM

# Everything lies in one folder of /home, of which a unit is shown its own files and nothing else.
T=$(mktemp -d -p /home oneiron-card.XXXXXXXX) || cannot "it makes a folder in /home"
export T
unset ONEIRON_AS ONEIRON_TURN_TRACE ONEIRON_STEP_PROFILE
export HOME=$T ONEIRON_DOOR=$T/keys/door
ENGINE="" TALK="" OTHERS=""
systemctl is-active --quiet oneiron.slice && OTHERS=yes

ended() { [ -z "$1" ] || { kill "$1"; wait "$1"; }; } 2> /dev/null

clean() {
  trap '' HUP INT TERM
  ended "$TALK"
  ended "$ENGINE"
  # What tells why a unit did or did not run is kept beside the folder before it goes: the program's log, and the
  # journal of the units it made.
  local kept=$T.kept
  if mkdir -m 0700 "$kept"; then
    [ ! -e "$T/engine.log" ] || cp "$T/engine.log" "$kept/engine.log"
    ls -la "$T/state/units/" > "$kept/units.txt" 2>&1
    echo "train_order_on_a_card.sh: the program's log and the list of its units are kept in $kept" >&2
  fi
  local claim unit one
  for claim in "$T"/state/units/*.claim; do
    [ -e "$claim" ] || continue
    unit=oneiron-job-$(basename "$claim" .claim)
    # One unit at a time: the manager stops none of the units of a call that names one it does not hold.
    for one in "$unit-cutoff.timer" "$unit.path" "$unit-record-ok.path" "$unit-record-fail.path" "$unit.service" "$unit-record-ok.service" "$unit-record-fail.service" "$unit.slice"; do
      systemctl stop "$one"
    done
    systemctl reset-failed "$unit.service" "$unit-record-ok.service" "$unit-record-fail.service" "$unit-cutoff.service"
  done
  # The manager keeps the slices that the units of all orders lie in: each goes too once no unit is left in it, the
  # inner one first.
  local slice
  for slice in oneiron.slice/oneiron-job.slice oneiron.slice; do
    if [ -d "/sys/fs/cgroup/$slice" ] && [ -z "$(find "/sys/fs/cgroup/$slice" -mindepth 1 -type d -print -quit)" ]; then
      systemctl stop "${slice##*/}"
    fi
  done
  if [ -f "$T/planted.path" ]; then
    local planted
    planted=$(cat "$T/planted.path" 2>/dev/null || true)
    case "$planted" in
      /oneiron-planted-*) rm -rf --one-file-system "$planted" || true ;;
    esac
  fi
  if mountpoint -q "$T/disk"; then umount "$T/disk" || umount --lazy "$T/disk"; fi
  rm -rf --one-file-system "$T" || cannot "it leaves $T behind"
}
trap clean EXIT
trap 'exit 2' HUP INT TERM

# A unit's disk is bounded by the size of the filesystem its folder lies on, so that is one of its own.
chmod 0711 "$T" && mkdir "$T/mirror" "$T/disk" && mkdir -m 0700 "$T/state" \
  && mount -t tmpfs -o size=64m,mode=0711,nosuid,nodev oneiron-card "$T/disk" && mkdir -m 0700 "$T/disk/scratch" \
  || cannot "its folders cannot be made"

# The program that both runs pin, and that is run by hand: `prove.py <rows> <settings> <result>`.
cat > "$T/prove.py" <<'PY'
"""Tells which cards it sees, walks the unit's view for host sockets when asked, then runs the command."""
import errno
import json
import os
import re
import socket
import stat
import subprocess
import sys

# Virtual kernel filesystems that hold no Unix domain socket files.
VIRTUAL_FS = frozenset({
    "autofs",
    "binfmt_misc",
    "bpf",
    "cgroup",
    "cgroup2",
    "configfs",
    "debugfs",
    "devpts",
    "efivarfs",
    "fusectl",
    "hugetlbfs",
    "mqueue",
    "nfsd",
    "proc",
    "pstore",
    "rpc_pipefs",
    "securityfs",
    "sysfs",
    "tracefs",
})
SOCKET_KINDS = (
    ("stream", socket.SOCK_STREAM),
    ("dgram", socket.SOCK_DGRAM),
    ("seqpacket", socket.SOCK_SEQPACKET),
)


def opens(node):
    try:
        os.close(os.open(f"/dev/{node}", os.O_RDWR))
    except OSError:
        return False
    return True


def printed(words):
    """What a program printed, or None and why: it did not start, or did not end well."""
    try:
        done = subprocess.run(words, stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace")
    except OSError as error:
        return None, str(error)
    if done.returncode:
        return None, f"it ended with {done.returncode}: {(done.stdout + done.stderr).strip()[-1500:]}"
    return done.stdout.strip(), None


def unescape_mount(path):
    return re.sub(r"\\([0-7]{3})", lambda match: chr(int(match.group(1), 8)), path)


def walk_mounts():
    """Every non-virtual mount point visible in this process's mount namespace."""
    mounts = set()
    try:
        with open("/proc/self/mountinfo", encoding="utf-8", errors="surrogateescape") as file:
            for line in file:
                head, sep, tail = line.partition(" - ")
                if not sep:
                    continue
                fields = head.split()
                after = tail.split()
                if len(fields) < 5 or not after:
                    continue
                if after[0] in VIRTUAL_FS:
                    continue
                mount = unescape_mount(fields[4])
                if mount.startswith("/"):
                    mounts.add(mount)
    except OSError:
        pass
    mounts.add("/")
    return sorted(mounts)


def socket_files_under(roots):
    """All socket files (and symlinks to sockets) visible under each mount, -xdev per mount."""
    found = set()
    for root in roots:
        try:
            root_st = os.lstat(root)
        except OSError:
            continue
        if stat.S_ISSOCK(root_st.st_mode):
            found.add(root)
            continue
        if not stat.S_ISDIR(root_st.st_mode):
            continue
        root_dev = root_st.st_dev
        stack = [root]
        while stack:
            folder = stack.pop()
            try:
                entries = os.scandir(folder)
            except OSError:
                continue
            with entries:
                for entry in entries:
                    try:
                        st = entry.stat(follow_symlinks=False)
                    except OSError:
                        continue
                    if stat.S_ISSOCK(st.st_mode):
                        found.add(entry.path)
                    elif stat.S_ISLNK(st.st_mode):
                        try:
                            target = os.stat(entry.path)
                        except OSError:
                            continue
                        if stat.S_ISSOCK(target.st_mode):
                            found.add(entry.path)
                    elif stat.S_ISDIR(st.st_mode) and st.st_dev == root_dev:
                        stack.append(entry.path)
    return sorted(found)


def connect_one(path, kind):
    with socket.socket(socket.AF_UNIX, kind) as sock:
        sock.settimeout(1.0)
        if len(os.fsencode(path)) < 104:
            sock.connect(path)
        else:
            parent, name = os.path.split(path)
            cwd = os.getcwd()
            try:
                os.chdir(parent)
                sock.connect(f"./{name}")
            finally:
                os.chdir(cwd)


def probe_socket(path):
    """Tries AF_UNIX connect() on `path`; returns (True, kind) if it answers, else (False, error)."""
    last = "unknown"
    for label, kind in SOCKET_KINDS:
        try:
            connect_one(path, kind)
            return True, label
        except TimeoutError:
            return True, f"{label}:timeout"
        except OSError as error:
            if error.errno in (errno.EAGAIN, errno.EINPROGRESS):
                return True, f"{label}:busy"
            name = errno.errorcode.get(error.errno, str(error.errno)) if error.errno else str(error)
            last = f"{label}:{name}"
            if error.errno in (errno.EPROTOTYPE, errno.EOPNOTSUPP):
                continue
            if error.errno == errno.EAFNOSUPPORT:
                return False, last
    return False, last


def normalize_path(path):
    norm = os.path.normpath(path)
    return "/" if norm == "/" else norm.rstrip("/")


def all_mounts(mountinfo="/proc/self/mountinfo"):
    """Every mount target path in mountinfo (virtual and non-virtual), normalized."""
    mounts = set()
    try:
        with open(mountinfo, encoding="utf-8", errors="surrogateescape") as file:
            for line in file:
                head, sep, _ = line.partition(" - ")
                if not sep:
                    continue
                fields = head.split()
                if len(fields) < 5:
                    continue
                mount = unescape_mount(fields[4])
                if mount.startswith("/"):
                    mounts.add(normalize_path(mount))
    except OSError:
        pass
    return sorted(mounts)


def walk_view(root="/", stop_dirs=(), mountinfo="/proc/self/mountinfo", max_entries=4096):
    """Walk everything this process can list or stat starting from `root`.

    `stop_dirs` holds named directory subtrees (taken from the printed list) whose interiors need
    not be enumerated entry by entry; every parent directory and every non-stop directory is listed
    in full. `/run`, `/var/run`, and `/dev/shm` are always listed to verify they are empty.
    """
    root_norm = normalize_path(root)
    stop_set = {normalize_path(p) for p in stop_dirs}
    seen = {"/"}
    mounts = all_mounts(mountinfo) if root_norm == "/" and mountinfo else []
    for mount in mounts:
        seen.add(mount)
    truncated = False

    def to_virtual(phys):
        if root_norm == "/":
            return normalize_path(phys)
        rel = os.path.relpath(phys, root_norm)
        return "/" if rel == "." else normalize_path("/" + rel)

    def to_physical(vpath):
        if root_norm == "/":
            return vpath
        return root_norm if vpath == "/" else os.path.join(root_norm, vpath.lstrip("/"))

    stack = [("/", root_norm)]
    visited = {"/"}
    while stack:
        vfolder, pfolder = stack.pop()
        try:
            entries = os.scandir(pfolder)
        except OSError:
            continue
        with entries:
            for entry in entries:
                vpath = to_virtual(entry.path)
                seen.add(vpath)
                try:
                    st = entry.stat(follow_symlinks=False)
                except OSError:
                    continue
                if stat.S_ISDIR(st.st_mode) and vpath not in stop_set and vpath not in visited:
                    if len(seen) >= max_entries:
                        truncated = True
                    else:
                        visited.add(vpath)
                        stack.append((vpath, entry.path))

    empty_private = {}
    for vdir in ("/run", "/var/run", "/dev/shm"):
        pdir = to_physical(vdir)
        children = []
        try:
            with os.scandir(pdir) as entries:
                for entry in entries:
                    vchild = to_virtual(entry.path)
                    seen.add(vchild)
                    children.append(vchild)
        except OSError:
            pass
        empty_private[vdir] = sorted(children)

    return {
        "root": root_norm,
        "mounts": mounts,
        "seen": sorted(seen),
        "truncated": truncated,
        "empty_private": empty_private,
        "cwd": os.getcwd(),
    }


def can_see_path(path):
    """True if this process can lstat, stat, list, or open `path`."""
    for check in (os.lstat, os.stat):
        try:
            check(path)
            return True
        except OSError:
            pass
    try:
        os.listdir(path)
        return True
    except OSError:
        pass
    try:
        fd = os.open(path, os.O_RDONLY)
        os.close(fd)
        return True
    except OSError:
        pass
    return False


def probe_planted(planted):
    """Check whether the unit can open, list, stat, or connect to the planted paths."""
    dir_path = planted["dir"]
    file_path = planted["file"]
    sock_path = planted["socket"]
    file_rw = False
    try:
        fd = os.open(file_path, os.O_RDWR)
        os.close(fd)
        file_rw = True
    except OSError:
        pass
    answered, detail = probe_socket(sock_path)
    return {
        "dir": dir_path,
        "file": file_path,
        "socket": sock_path,
        "dir_seen": can_see_path(dir_path),
        "file_seen": can_see_path(file_path) or file_rw,
        "socket_seen": can_see_path(sock_path),
        "socket_answered": answered,
        "socket_detail": detail,
    }


def audit_sockets(roots=None):
    mounts = sorted(roots) if roots is not None else walk_mounts()
    seen = []
    reachable = []
    for path in socket_files_under(mounts):
        answered, detail = probe_socket(path)
        seen.append({"path": path, "answered": answered, "detail": detail})
        if answered:
            reachable.append({"path": path, "kind": detail})
    return {"mounts": mounts, "seen": seen, "reachable": reachable}


def main():
    _, settings_path, result = sys.argv[1:]
    with open(settings_path, encoding="utf-8") as file:
        settings = json.load(file)
    # By hand the runs come in parts and do not walk the unwalled host.
    runs = int(os.environ.pop("RUNS", settings["runs"]))
    skip_sockets = bool(os.environ.pop("SKIP_SOCKET_WALK", ""))
    skip_view = bool(os.environ.pop("SKIP_VIEW_WALK", ""))
    view = (
        walk_view("/", stop_dirs=settings.get("walk_stop", ()))
        if settings.get("walk_view") and not skip_view
        else None
    )
    planted = (
        probe_planted(settings["planted"])
        if settings.get("planted") and not skip_view
        else None
    )
    sockets = audit_sockets() if settings.get("walk_sockets") and not skip_sockets else None
    listed, _ = printed(["nvidia-smi", "-L"])
    told = {
        "opened": [node for node in os.listdir("/dev") if re.fullmatch(r"nvidia\d+", node) and opens(node)],
        "listed": re.findall(r"\(UUID: (GPU-[^)]+)\)", listed or ""),
        "view": view,
        "planted": planted,
        "sockets": sockets,
        "seconds": [],
        "says": None,
        "failed": None,
    }
    for _ in range(runs):
        said, told["failed"] = printed(settings["command"])
        if said is None:
            break
        *says, span = said.rsplit(maxsplit=1) or [""]
        try:
            told["seconds"].append(float(span))
        except ValueError:
            told["failed"] = f"the last word it printed is no number of seconds: {said[-1500:]!r}"
            break
        told["says"] = "".join(says)[-1500:]
    with open(result, "w", encoding="utf-8") as file:
        json.dump(told, file)


if __name__ == "__main__":
    main()
PY

cat > "$T/copy_on_the_card.py" <<'PY'
"""Copies 256 MiB from one half of a buffer on the card to the other, 4,096 times. Prints what it used, and how long."""
import ctypes
import time

SIZE, TIMES = 256 << 20, 4096
cuda = ctypes.CDLL("libcuda.so.1")


def ok(status):
    if status:
        word = ctypes.c_char_p()
        cuda.cuGetErrorName(status, ctypes.byref(word))
        raise SystemExit(f"libcuda.so.1 answers {(word.value or b'').decode()} ({status})")


version, card, context, name = ctypes.c_int(), ctypes.c_int(), ctypes.c_void_p(), ctypes.create_string_buffer(128)
buffer = ctypes.c_uint64()
ok(cuda.cuInit(0))
ok(cuda.cuDriverGetVersion(ctypes.byref(version)))
ok(cuda.cuDeviceGet(ctypes.byref(card), 0))
ok(cuda.cuDeviceGetName(name, 128, card))
ok(cuda.cuCtxCreate_v2(ctypes.byref(context), 0, card))
ok(cuda.cuMemAlloc_v2(ctypes.byref(buffer), ctypes.c_size_t(2 * SIZE)))


def copies(times):
    for _ in range(times):
        ok(cuda.cuMemcpyDtoD_v2(ctypes.c_uint64(buffer.value + SIZE), buffer, ctypes.c_size_t(SIZE)))
    ok(cuda.cuCtxSynchronize())


copies(TIMES // 8)  # not timed: the card's clocks rise
start = time.perf_counter()
copies(TIMES)
seconds = time.perf_counter() - start
print(f"libcuda.so.1 of CUDA {version.value // 1000}.{version.value % 1000 // 10}, {name.value.decode()}:", seconds)
PY

# The talk with the vault, in two halves: `talk.py company` before the machine serves its scope, `talk.py orders` after.
cat > "$T/talk.py" <<'PY'
import json
import os
import pwd
import re
import secrets
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from xml.etree import ElementTree

T = None
ACCOUNT = None
MEMORY_MIB = 0
LONGEST_S = 0
DISK_MIB = 64
PLACE = None
SCOPE = None
FACTS = None
blake3 = None
given_out = None
number = None


def _init_runtime():
    global T, ACCOUNT, MEMORY_MIB, LONGEST_S, PLACE, SCOPE, FACTS, blake3, given_out, number
    T = Path(os.environ["T"])
    sys.path.insert(0, os.environ["TREE"] + "/tools/house/kit")
    from orders import blake3 as _blake3, given_out as _given_out, number as _number

    blake3, given_out, number = _blake3, _given_out, _number
    ACCOUNT = pwd.getpwnam(os.environ["JOB_ACCOUNT"])
    MEMORY_MIB, LONGEST_S = int(os.environ["JOB_MEMORY_MIB"]), int(os.environ["JOB_SECONDS"])
    PLACE = json.loads((T / "place.json").read_text())
    SCOPE, FACTS = T / "scope.json", T / "facts.json"


def normalize_path(path):
    norm = os.path.normpath(path)
    return "/" if norm == "/" else norm.rstrip("/")


def ancestors_of(paths):
    ancestors = set()
    for raw in paths:
        cur = normalize_path(raw)
        while cur != "/":
            cur = os.path.dirname(cur)
            ancestors.add(cur)
    return ancestors


def judge_view(seen, named):
    """Judge a unit's walked view strictly from the printed list `named` alone.

    Every path in `seen` must equal a named entry, lie strictly under a named entry, or be a
    strict ancestor folder of a named entry (whose own children are in `seen`, so any unnamed child
    inside an ancestor folder is reported outside). Returns the sorted list of outside paths.
    """
    allowed = sorted({normalize_path(p) for p in named})
    allowed_set = set(allowed)
    if "/" in allowed_set:
        raise ValueError("named list must never contain '/'")
    ancestors = ancestors_of(allowed)
    outside = []
    for raw in seen:
        path = normalize_path(raw)
        if path in allowed_set or path in ancestors:
            continue
        if any(path.startswith(entry + "/") for entry in allowed):
            continue
        outside.append(path)
    return sorted(set(outside))


def order_named_entries(stage, scratch):
    """The exact paths the order named for a unit: staged entry, pinned inputs, and its scratch."""
    stage_path = Path(stage)
    entries = [normalize_path(str(stage_path / "start"))]
    run_dir = stage_path / "run"
    for dirpath, _, filenames in os.walk(run_dir):
        for name in sorted(filenames):
            entries.append(normalize_path(os.path.join(dirpath, name)))
    entries.append(normalize_path(str(scratch)))
    return sorted(set(entries))


def owner_readable_paths():
    """Extra host paths the machine's Owner named (`machine.unit_readable_paths`), or [] if unset
    or unreadable."""
    try:
        reading = call("setting.read", "machine.unit_readable_paths")["output"]
    except SystemExit:
        return []
    if not isinstance(reading, dict) or reading.get("standing") != "Settled":
        return []
    value = reading.get("value")
    if not isinstance(value, dict) or not isinstance(value.get("List"), list):
        return []
    paths = []
    seen = set()
    for item in value["List"]:
        if not isinstance(item, dict) or not isinstance(item.get("Text"), str):
            return []
        text = item["Text"]
        if text not in seen:
            seen.add(text)
            paths.append(text)
    return paths


def build_named_list(stage, scratch, machine_base, owner_readable=()):
    """Build the printed named list for one unit from order, device/kernel views, machine base,
    and any extra paths the machine's Owner named (`machine.unit_readable_paths`)."""
    by_source = {
        "order": order_named_entries(stage, scratch),
        "device": ["/dev", "/run", "/var/run", "/dev/shm"],
        "kernel": ["/proc", "/sys"],
        "base": [normalize_path(entry["path"]) for entry in machine_base],
        "owner": [normalize_path(path) for path in owner_readable],
    }
    flat = sorted(
        set(
            by_source["order"]
            + by_source["device"]
            + by_source["kernel"]
            + by_source["base"]
            + by_source["owner"]
        )
    )
    return by_source, flat



def is_release_id(text):
    """True iff `text` is a 66-lowercase-hex release id."""
    return isinstance(text, str) and bool(re.fullmatch(r"[0-9a-f]{66}", text))


def read_end_release(end_path):
    """Read the `release` field from `<key>.end`, or None if missing/malformed."""
    path = Path(end_path)
    if not path.is_file():
        return None
    lines = path.read_text(errors="replace").splitlines()
    if not lines or lines[0] != "oneiron-job-end 1":
        return None
    for line in lines[1:]:
        tag, _, value = line.partition(" ")
        if tag == "release":
            return value
    return None


def read_recorded_release(release_path):
    """Read the first line of `<unit>.release`, or None if missing."""
    path = Path(release_path)
    if not path.is_file():
        return None
    lines = path.read_text(errors="replace").splitlines()
    return lines[0] if lines else ""


def systemctl_show(unit, props):
    """Query systemd properties for `unit`; returns None if systemctl fails (exit unknown)."""
    try:
        done = subprocess.run(
            ["systemctl", "show", unit, f"--property={','.join(props)}"],
            capture_output=True,
            text=True,
            env={"PATH": PATH},
        )
    except OSError:
        return None
    if done.returncode != 0:
        return None
    result = {}
    for line in done.stdout.splitlines():
        if "=" not in line:
            continue
        key, value = line.split("=", 1)
        if key == "ExecStopPost":
            if value:
                result[key] = f"{result[key]}\n{value}" if result.get(key) else value
            else:
                result.setdefault(key, "")
        else:
            result[key] = value
    return result


def check_exec_stop_post_blocks(raw):
    """Return failure strings for any non-empty ExecStopPost block that did not exit 0."""
    errors = []
    for block in (raw or "").splitlines():
        block = block.strip()
        if not block:
            continue
        code_m = re.search(r"\bcode=([^;}\s]+)", block)
        status_m = re.search(r"\bstatus=([^;}\s]+)", block)
        code = code_m.group(1) if code_m else None
        status = status_m.group(1) if status_m else None
        if code != "exited" or not (status == "0" or (status is not None and status.startswith("0/"))):
            errors.append(f"code={code!r} status={status!r} ({block})")
    return errors


def judge_unit_host_acts_and_release(unit, units_dir, whose, show_fn=systemctl_show):
    """Judge a unit's host acts (ExecStopPost, host recorder, cutoff) and `<unit>.release`.

    A recorder whose exit is not known counts as dead. Returns `(report_dict, failures)`.
    """
    units_dir = Path(units_dir)
    key_hex = unit[len("oneiron-job-"):] if unit.startswith("oneiron-job-") else unit
    failures = []

    svc_props = [
        "LoadState",
        "ActiveState",
        "Result",
        "ExecMainCode",
        "ExecMainStatus",
        "ExecStopPost",
        "InvocationID",
    ]
    svc = show_fn(f"{unit}.service", svc_props)
    if not isinstance(svc, dict):
        failures.append(f"{whose} service {unit}.service state is not known")
    else:
        if svc.get("LoadState") != "loaded":
            failures.append(f"{whose} service {unit}.service is not loaded (LoadState={svc.get('LoadState')!r})")
        if svc.get("ActiveState") != "inactive" or svc.get("Result") != "success":
            failures.append(
                f"{whose} service {unit}.service ended ActiveState={svc.get('ActiveState')!r} "
                f"Result={svc.get('Result')!r}"
            )
        if svc.get("ExecMainCode") != "1" or svc.get("ExecMainStatus") != "0":
            failures.append(
                f"{whose} service {unit}.service main process did not exit 0 "
                f"(ExecMainCode={svc.get('ExecMainCode')!r} ExecMainStatus={svc.get('ExecMainStatus')!r})"
            )
        for err in check_exec_stop_post_blocks(svc.get("ExecStopPost", "")):
            failures.append(f"{whose} service {unit}.service ExecStopPost did not exit 0: {err}")

    triggered_recorder = (
        f"{unit}-record-fail.service"
        if isinstance(svc, dict) and svc.get("ActiveState") == "failed"
        else f"{unit}-record-ok.service"
    )
    other_recorder = (
        f"{unit}-record-ok.service"
        if triggered_recorder.endswith("-record-fail.service")
        else f"{unit}-record-fail.service"
    )
    act_props = ["LoadState", "ActiveState", "Result", "ExecMainCode", "ExecMainStatus"]

    rec = show_fn(triggered_recorder, act_props)
    if not isinstance(rec, dict):
        failures.append(f"{whose} host recorder {triggered_recorder} exit is not known (counts as dead)")
    elif rec.get("LoadState") != "loaded":
        failures.append(
            f"{whose} host recorder {triggered_recorder} is not loaded "
            f"(LoadState={rec.get('LoadState')!r}; counts as dead)"
        )
    elif (
        rec.get("ActiveState") != "inactive"
        or rec.get("Result") != "success"
        or rec.get("ExecMainCode") != "1"
        or rec.get("ExecMainStatus") != "0"
    ):
        failures.append(
            f"{whose} host recorder {triggered_recorder} did not exit 0 "
            f"(ActiveState={rec.get('ActiveState')!r} Result={rec.get('Result')!r} "
            f"ExecMainCode={rec.get('ExecMainCode')!r} ExecMainStatus={rec.get('ExecMainStatus')!r})"
        )

    other_states = {}
    for host_unit in (other_recorder, f"{unit}-cutoff.service"):
        st = show_fn(host_unit, act_props)
        other_states[host_unit] = st
        if not isinstance(st, dict):
            failures.append(f"{whose} host act {host_unit} state is not known")
            continue
        if st.get("ActiveState") == "failed" or st.get("Result") not in ("", "success"):
            failures.append(
                f"{whose} host act {host_unit} failed "
                f"(ActiveState={st.get('ActiveState')!r} Result={st.get('Result')!r} "
                f"ExecMainCode={st.get('ExecMainCode')!r} ExecMainStatus={st.get('ExecMainStatus')!r})"
            )
        elif st.get("ExecMainCode") not in ("", "0") and not (
            st.get("ExecMainCode") == "1" and st.get("ExecMainStatus") == "0"
        ):
            failures.append(
                f"{whose} host act {host_unit} did not exit 0 "
                f"(ExecMainCode={st.get('ExecMainCode')!r} ExecMainStatus={st.get('ExecMainStatus')!r})"
            )

    end_path = units_dir / f"{key_hex}.end"
    release_path = units_dir / f"{unit}.release"
    end_release = read_end_release(end_path)
    recorded_release = read_recorded_release(release_path)

    if end_release is None:
        failures.append(f"{whose} end record {end_path.name} is missing or malformed")
    elif not is_release_id(end_release):
        failures.append(f"{whose} end release id is not 66 lowercase hex: {end_release!r}")

    if recorded_release is None:
        failures.append(f"{whose} host recorder wrote no {release_path.name}")
    elif not is_release_id(recorded_release):
        failures.append(
            f"{whose} {release_path.name} first line is not 66 lowercase hex: {recorded_release!r}"
        )
    elif end_release is not None and recorded_release != end_release:
        failures.append(
            f"{whose} {release_path.name} id {recorded_release} does not equal end release id {end_release}"
        )

    if isinstance(svc, dict):
        inv = svc.get("InvocationID", "")
        if inv:
            if not re.fullmatch(r"[0-9a-f]{32}", inv):
                failures.append(f"{whose} service InvocationID is malformed: {inv!r}")
            elif end_release is not None and f"01{inv}{'0' * 32}" != end_release:
                failures.append(
                    f"{whose} service InvocationID {inv} does not match end release id {end_release}"
                )

    report = {
        "unit": unit,
        "end_release": end_release,
        "recorded_release": recorded_release,
        "service": svc,
        "recorder": {"unit": triggered_recorder, "state": rec},
        "other_recorder": {"unit": other_recorder, "state": other_states.get(other_recorder)},
        "cutoff": {"unit": f"{unit}-cutoff.service", "state": other_states.get(f"{unit}-cutoff.service")},
        "ok": not failures,
        "failures": failures,
    }
    return report, failures


def plant_under_root(root="/", record_file=None):
    """Create a random folder under `root` with a world-r/w file and a listening AF_UNIX socket."""
    folder = os.path.join(root, f"oneiron-planted-{secrets.token_hex(8)}")
    if record_file is not None:
        Path(record_file).write_text(folder, encoding="utf-8")
    old_umask = os.umask(0)
    sock = None
    try:
        os.mkdir(folder, 0o777)
        os.chmod(folder, 0o777)
        file_path = os.path.join(folder, "secret.txt")
        with open(file_path, "w", encoding="utf-8") as file:
            file.write("planted-outside-unit-view\n")
        os.chmod(file_path, 0o666)
        sock_path = os.path.join(folder, "listen.sock")
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.bind(sock_path)
        os.chmod(sock_path, 0o666)
        sock.listen(4)
    except Exception:
        if sock is not None:
            sock.close()
        shutil.rmtree(folder, ignore_errors=True)
        raise
    finally:
        os.umask(old_umask)
    return {"dir": folder, "file": file_path, "socket": sock_path}, sock


def remove_planted(planted, sock):
    """Close the planted listening socket and remove the planted folder."""
    if sock is not None:
        try:
            sock.close()
        except OSError:
            pass
    folder = planted.get("dir") if planted else None
    if folder and os.path.basename(folder).startswith("oneiron-planted-"):
        shutil.rmtree(folder, ignore_errors=True)
# The path a unit has.
PATH = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"

# The files of a run by the names its command has for them. A run hands in weights: what this one says of itself goes
# home under the name of some.
SCRIPT, ROWS, SETTINGS, RESULT = "scripts/prove.py", "rows.jsonl", "settings.json", "told.safetensors"
ARGV = ["python3", "-I", "-B", SCRIPT, ROWS, SETTINGS, RESULT]
RUNS = 5
SKILL = """---
name: see-the-card
description: Tells which cards a run's unit sees, and times a command there.
---
Runs `scripts/prove.py`. It trains nothing.
"""

# What the two seats of a company may do (`LEAD` and `CARRIER` of proofs/proofs-host/src/seats.rs), and what a lead that
# trains may do beside it.
LEAD = """memory.read model.offers tasks.get tasks.brief tasks.dispatch notes.create gpu.workload.pin
    gpu.order.authorize gpu.order.place gpu.order.read gpu.order.by_key gpu.order.bound gpu.order.for_ticket
    gpu.order.cancel gpu.output.read gpu.order.status gpu.result.read talk.read.room setting.read"""
TRAINS = """memory.put_record skills.get train.prepare train.start train.pin_dispatch train.inputs train.take
    train.read train.result.file"""
CARRIER = """memory.read tasks.get tasks.brief gpu.order.by_key gpu.order.place_bound gpu.result.delivery
    gpu.result.reconcile"""


def cannot(why):
    print(f"train_order_on_a_card.sh: {why}", file=sys.stderr)
    sys.exit(2)


def oneiron(*words, seat=None, text=""):
    """What the program prints: at the Owner's door, or at the seats' door with a seat's key."""
    by = {} if seat is None else {"ONEIRON_DOOR": str(T / "seats")}
    key = [] if seat is None else ["--as", seat["folder"]]
    done = subprocess.run([os.environ["PROGRAM"], *key, *words], input=text, capture_output=True, text=True,
                          env={**os.environ, **by})
    if done.returncode:
        cannot(f"`oneiron {' '.join(words[:2])}` is refused: {(done.stdout + done.stderr).strip()[-1500:]}")
    return done.stdout


_UNSET = object()


def call(verb, args=None, seat=None, raw=None, place=_UNSET):
    """The whole answer of a call that is done: the Owner's, or a seat's. What the vault asks the Owner first, he
    approves."""
    if place is _UNSET:
        place = PLACE
    given = ["--args-stdin"] if raw is None else ["--args-raw", raw]
    words = ["call", verb, "--place", json.dumps(place), "--call", secrets.token_hex(16), *given]
    for _ in range(100):
        answer = json.loads(oneiron(*words, seat=seat, text=json.dumps(args) if raw is None else ""))
        if answer["answer"] == "done":
            return answer
        for ask in call("checkin.open_asks")["output"]:
            call("checkin.answer", {"ask": ask["ask"], "effect": ask["effect"], "reply": "ApproveOnce",
                                    "proof": "ConfirmByHand"})
        time.sleep(0.1)
    cannot(f"{verb} is held, and no yes of the Owner's lets it go")


def told_by(*words):
    """What a program of this machine prints, found as a unit finds it."""
    return subprocess.run(words, capture_output=True, text=True, check=True, env={"PATH": PATH}).stdout


def cards():
    """The cards of this machine by their own nodes: the id and the name of each."""
    found = ElementTree.fromstring(told_by("nvidia-smi", "-q", "-x")).iter("gpu")
    return {f"nvidia{card.findtext('minor_number')}": {"id": card.findtext("uuid"),
                                                       "name": card.findtext("product_name")} for card in found}


def named_card():
    """The card this script was told to use."""
    asked, found = os.environ["CARD"], list(cards().values())
    fit = [card for card in found if asked == card["id"]] or [card for card in found if asked == card["name"]]
    if len(fit) != 1:
        cannot(f"{len(fit)} cards of this machine are {asked!r}; it has {json.dumps(found)}")
    return fit[0]


def company():
    """The Owner's part: the packs, a lead and a carrier with a room, a line of seconds, and this machine set to run
    the orders of the lead. Leaves the scope's file for the program, and the facts for `orders`."""
    named_card()
    about = json.loads(oneiron("status"))
    owner, machine = about["first_person"], about["machine"]
    for pack in "talk notes tasks model wire_chat budget linux-scope gpu skills train".split():
        oneiron("install", pack)

    def owner_does(verb, args=None, raw=None):
        return call(verb, args, raw=raw)["output"]

    def sets(key, value, at="Vault"):
        owner_does("setting.set", {"key": key, "place": at, "value": value})

    def seat(label):
        invited = owner_does("people.invite", {"kind": "Agent", "label": label, "lasts": 86_400_000, "by_link": False,
                                               "asks_account": False})
        owner_does("people.accept", {"invitation": invited["invitation"]})
        person, folder = invited["person"], str(T / label)
        owner_does("machine.name_agent", {"agent": person, "machine": machine, "moved_from": None})
        key = json.loads(oneiron("key", "new", folder, "--person", person))
        owner_does("people.enrol_key", raw=key["args_raw"])
        return {"id": person, "folder": folder}

    def grant(kind, holder, powers, maxima=None):
        given = call("grant.give", {
            "holder": {"kind": kind, "id": holder}, "role": None, "powers": powers.split(), "reach": {"At": PLACE},
            "kind": "Ordinary", "line_maxima": maxima or {}, "widens": None})
        rows = given["receipt"]["changed"]
        return next(bytes(row["key"]).hex() for row in rows if row["table"] == "grant.grant")

    call("checkin.write_mode_row", {"Put": {
        "id": "01" + secrets.token_hex(32), "about": {"Class": "checkin.class.reversible_work"}, "at": "Vault",
        "whom": "Everyone", "mode": "NeverAsk", "author": {"PolicyHolder": owner}}}, place=None)
    cap = 4 * LONGEST_S
    line = owner_does("line.open", {"payer": owner, "unit": {"class": "ComputeSeconds", "name": "second"},
                                    "place": PLACE, "issuer": None})
    sets("line.cap", {"Int": cap}, at={"Item": line})
    lead, carrier = seat("lead"), seat("carrier")
    room = owner_does("scope.make_room")
    for one in (lead, carrier):
        owner_does("scope.add_to_room", {"room": room, "who": one["id"], "history": "Full", "role": None})
    owner_does("grant.give_role", {"holder": {"kind": "Person", "id": lead["id"]}, "role": "member",
                                   "reach": {"At": PLACE}})
    orders = grant("Person", lead["id"], LEAD, {line: cap})
    grant("Person", lead["id"], TRAINS)
    grant("Person", carrier["id"], CARRIER)
    # The holder of a pack's Grant is an id of the pack's name (`pack_holder`, core/core-decls/src/grant.rs).
    purpose, pack = b"gate.pack_holder", b"gpu"
    framed = (bytes([1]) + len(purpose).to_bytes(2, "little") + purpose + (1).to_bytes(4, "little")
              + len(pack).to_bytes(8, "little") + pack)
    grant("Pack", "01" + blake3(framed), "tasks.get tasks.brief memory.read model.offers")
    grant("Machine", machine, "gpu.result.observe gpu.result.finish gpu.report.intake gpu.machine.report")

    def limit(person):
        of = {"provider": "linux-scope", "payer": owner, "class": "ComputeSeconds", "unit": "second"}
        return {"scope": {"line": of, "place": PLACE, "account": None, "person": person, "tree": None,
                          "project": None, "purpose": None},
                "aliases": [], "owner": owner, "kind": "Authority", "from": 0, "until": 2**63 - 1, "zone": "UTC",
                "windows": [], "cap": cap, "max_price": None, "slots": None, "permission": "01" + secrets.token_hex(32)}

    owner_does("budget.limits.change", {
        "source": "caps", "place": PLACE, "revision": 1, "replaces": None, "words": "The seconds of two orders.",
        "spoken_at": int(time.time() * 1000), "limits": [limit(None), limit(lead["id"])]})

    def way(via, kind):
        return {"Map": {"via": {"Text": via}, "accepts": {"List": [{"Text": kind}]}}}

    handlers = {"Map": {"ask": way("relay", "ask"), "job": way("ticket", "job")}}
    sets("talk.carry", {"Map": {PLACE["world"] + ":*:*:*": {"Map": {
        "room": {"Text": room}, "lead": {"Text": lead["id"]}, "handlers": handlers}}}})
    sets("talk.wake.clock", {"Map": {PLACE["world"]: {"Map": {
        "gap_s": {"Int": 1}, "per_hour": {"Int": 60}, "deadline_s": {"Int": 120}}}}})
    owner_does("notes.create", {"kind": "observation", "title": "resumed", "tags": ["wake-pause"], "about": [],
                                "text": "resumed", "overrides": {}, "source": "UserStated", "written_from": [],
                                "origin": None})
    for loop in ("gpu.loop.place_every", "gpu.loop.serve_every"):
        sets(loop, {"Map": {"every_ms": {"Int": 1_000}}})
    sets("gpu.scope.filled_by", {"Text": "linux-scope"}, at={"Machine": machine})
    sets("gpu.machine.execution", {"Name": "on"}, at={"Machine": machine})
    skill = owner_does("skills.save", {
        "file": SKILL, "protected": False, "shipped_by": None,
        "files": [{"path": f"scripts/{name}", "bytes": list((T / name).read_bytes())}
                  for name in ("prove.py", "copy_on_the_card.py")]})

    SCOPE.write_text(json.dumps({
        "machine": machine, "place": PLACE, "room": room, "lead": lead["id"], "mirror": str(T / "mirror"),
        "state": str(T / "state"), "scratch": str(T / "disk/scratch"), "account": ACCOUNT.pw_name, "line": line,
        "unit": "second"}))
    FACTS.write_text(json.dumps({"machine": machine, "lead": lead, "carrier": carrier, "room": room, "grant": orders,
                                 "skill": skill}))


class Company:
    """The lead's and the carrier's part, by the facts that `company` left."""

    def __init__(self):
        self.facts = json.loads(FACTS.read_text())
        # A plan names a tool in the one version that it is to have.
        self.python = {"name": "python3", "version": told_by("python3", "--version").split()[-1]}

    def lead(self, verb, args):
        return call(verb, args, seat=self.facts["lead"])["output"]

    def started(self, label, devices, settings):
        """A run of the lead's, pinned to its machine and to a ticket of its own, its files laid out for the unit."""
        facts, settings = self.facts, json.dumps(settings).encode()
        row = self.lead("memory.put_record", {
            "kind": "memory.record", "text": json.dumps({"order": label}), "fields": {}, "source": "Generated",
            "level": 1, "written_from": [], "origin": [], "occurred": None})
        cut = self.lead("train.prepare", {"seat": {"Role": {"role": "chat"}}, "rows": [row], "held_out_permille": 0,
                                          "order": "Input", "holdout": "None"})
        nothing = {"objective": label, "intent": "", "limits": [], "read_first": [], "done_means": [], "ask_when": []}
        task = call("tasks.create", {
            "line": label, "role": "Task", "assignee": None, "brief": nothing, "parent": None, "waits_on": [],
            "due": None, "type_ref": None, "open_to_take": False, "watch": False, "origin": None,
            "written_from": []})["output"]["task"]
        self.lead("tasks.dispatch", {"gives": [{"task": task, "to": facts["carrier"]["id"]}]})
        read = call("tasks.get", seat=facts["lead"], raw=number(33).hex() + task + "01")
        ticket = "01" + secrets.token_hex(32)
        request = self.lead("notes.create", {
            "kind": "observation", "title": f"request job: ticket:{ticket}", "tags": ["request", "request-job"],
            "about": [], "text": f"ticket:{ticket}", "overrides": {}, "source": "Generated", "written_from": [],
            "origin": None})["note"]
        plan = {
            "argv": ARGV, "settings": list(settings), "base": "Scratch",
            "layout": {"nodes": 1, "processes": 1, "rows": ROWS, "settings": SETTINGS, "base": None},
            "resources": {"threads": 1, "memory_mib": MEMORY_MIB, "disk_mib": DISK_MIB, "devices": devices,
                          "tools": [self.python], "whole_machine": False},
            "placement": [facts["machine"]],
            "destination": {"Ticket": {"ticket": ticket, "request": request}},
            "evaluation": {"harness": "none@1", "settings": [],
                           "cases": [{"id": "none", "input": list(bytes.fromhex(blake3(b"")))}]},
            "writes": [["Weights", RESULT]],
        }
        pinned = self.lead("train.start", {"run": cut["run"], "skill": facts["skill"]["skill"], "program": None,
                                           "plan": plan})
        stage = oneiron("train-stage", cut["run"], "--local-scope", str(SCOPE), seat=facts["lead"]).strip()
        return {"label": label, "run": cut["run"], "stage": stage, "ticket": ticket, "request": request, "task": task,
                "given": given_out(bytes.fromhex(read["output_raw"])),
                "workload": pinned["state"]["Ticketed"]["workload"],
                "inputs": [[ROWS, cut["training"]["hash"]], [SETTINGS, list(bytes.fromhex(blake3(settings)))]]}

    def ended(self, run):
        """Has the order of a started run placed, and waits for its end: what its unit told, and the run's report."""
        facts, label, given, now = self.facts, run["label"], run["given"], int(time.time() * 1000)
        cutoff = LONGEST_S * 1000
        order = {
            "workload": run["workload"], "request": None, "cutoff_ms": cutoff,
            "limits": {"machines": [facts["machine"]], "devices": [], "caps": []},
            "wishes": {"machine": None, "warm": [], "role": ""}, "class": "Normal",
            "wait": {"Until": now + cutoff + 600_000}, "retry_on": [], "rent_from": None, "after": None,
            "output_to": run["request"],
        }
        ticket = {
            "ticket": run["ticket"], "assignment": given, "need": label, "prompt": f"run {label}", "difficulty": "Easy",
            "deliverable": RESULT,
            "target": {"place": PLACE, "lead": facts["lead"]["id"], "carrier": facts["carrier"]["id"],
                       "room": facts["room"], "request": run["request"], "task": run["task"],
                       "dispatch": given["given"], "attempt": given["attempt"], "grant": facts["grant"]},
            "budget": LONGEST_S, "unit": "second", "deadline": now + cutoff + 1_200_000, "entry": SCRIPT,
            "inputs": run["inputs"], "model": "scratch", "revision": facts["skill"]["hash"], "rule": "none@1",
            "verdict_file": RESULT, "recipient": facts["lead"]["id"], "order": order,
        }
        self.lead("gpu.order.authorize", ticket)
        placed = call("gpu.order.place_bound", {
            "ticket": run["ticket"], "request": run["request"], "expected": ticket}, seat=facts["carrier"])["output"]
        until = time.monotonic() + LONGEST_S + 120
        while True:
            state = self.lead("train.take", {"run": run["run"]})["state"]
            if state == "KeptUnproved":
                break
            if not (isinstance(state, dict) and state.keys() & {"Ticketed", "Ordered"}) or time.monotonic() > until:
                order = self.lead("gpu.order.read", {"order": placed["order"]})
                order = {name: order[name] for name in ("state", "placements", "attempts")}
                cannot(f"the order that {label} came to {json.dumps(state)}: {json.dumps(order)}")
            time.sleep(2)
        seen = self.lead("train.read", {"run": run["run"]})["tails"]
        ask = {"run": run["run"], "name": RESULT, "from": 0, "len": seen["files"][0]["bytes"]}
        return json.loads(bytes(self.lead("train.result.file", ask)["bytes"])), seen["ran_on"]


def by_hand(stage, card, runs):
    """What the program of a stage tells when this script starts it as the unit does, in a folder on the units' disk."""
    with tempfile.TemporaryDirectory(dir=T / "disk", prefix="by-hand-") as folder:
        os.chown(folder, ACCOUNT.pw_uid, ACCOUNT.pw_gid)
        # Nothing walls the other cards off here, so the command is told which one is meant.
        env = {
            "PATH": PATH,
            "HOME": "/",
            "CUDA_VISIBLE_DEVICES": card["id"],
            "RUNS": str(runs),
            "SKIP_SOCKET_WALK": "1",
            "SKIP_VIEW_WALK": "1",
        }
        started = subprocess.Popen([f"{stage}/start", *ARGV], cwd=folder, env=env, stdin=subprocess.DEVNULL,
                                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, user=ACCOUNT.pw_uid,
                                   group=ACCOUNT.pw_gid, extra_groups=[], start_new_session=True)
        try:
            said, _ = started.communicate(timeout=LONGEST_S)
        except subprocess.TimeoutExpired:
            cannot(f"the command takes longer than {LONGEST_S} seconds by hand: give it more in JOB_SECONDS")
        finally:
            if started.poll() is None:
                os.killpg(started.pid, signal.SIGKILL)
        if started.returncode:
            cannot(f"by hand, {SCRIPT} ended with {started.returncode}: {said[-1500:]}")
        told = json.loads(Path(folder, RESULT).read_text())
    if told["failed"]:
        cannot(f"the command fails by hand: {told['failed']}")
    return told


def orders(command):
    """The two orders, the runs by hand between them, and the object that this script prints."""
    card, nodes, lab = named_card(), cards(), Company()
    machine_base = json.loads(oneiron("unit-base"))
    if not isinstance(machine_base, list) or not machine_base or not all(
        isinstance(e, dict) and e.get("path") and e.get("needed_by") for e in machine_base
    ):
        cannot(f"oneiron unit-base returned an invalid machine base: {machine_base!r}")
    owner_paths = owner_readable_paths()
    walk_stop = sorted(
        {normalize_path(e["path"]) for e in machine_base if os.path.isdir(e["path"])}
        | {normalize_path(p) for p in owner_paths if os.path.isdir(p)}
        | {"/proc", "/sys", "/dev"}
    )
    claim = {"kind": "gpu", "count": 1, "memory_mib": 0, "features": [card["id"].lower()], "sharing": "Exclusive"}
    failed = []

    def judged(told, report, given):
        ids = {nodes[node]["id"] if node in nodes else node for node in told["opened"]} | set(told["listed"])
        whose = f"the unit that named {given or 'no card'}"
        if ids != ({given} if given else set()):
            failed.append(f"{whose} saw {', '.join(sorted(ids)) or 'no card'}")
        if report is None:
            failed.append(f"no report says what {whose} ran on")
        elif (named := report["card"] and report["card"]["id"]) != given:
            failed.append(f"the report on {whose} names {named or 'no card'}")
        return {"saw": sorted(ids), "report": report}

    def run_and_find_scratch(run_spec):
        scratch_root = T / "disk/scratch"
        units_dir = T / "state/units"
        before = set(os.listdir(scratch_root))
        claims_before = {p.name for p in units_dir.glob("*.claim")} if units_dir.is_dir() else set()
        unit_out, unit_report = lab.ended(run_spec)
        added = sorted(set(os.listdir(scratch_root)) - before)
        if len(added) != 1:
            cannot(f"expected one scratch directory for {run_spec['label']}, saw {added!r}")
        claims_added = sorted(
            ({p.name for p in units_dir.glob("*.claim")} if units_dir.is_dir() else set()) - claims_before
        )
        if len(claims_added) != 1:
            cannot(f"expected one unit claim for {run_spec['label']}, saw {claims_added!r}")
        unit_name = "oneiron-job-" + claims_added[0][:-len(".claim")]
        return unit_out, unit_report, str(scratch_root / added[0]), unit_name

    def judge_unit_view(unit_out, stage, host_scratch, whose):
        view = unit_out.get("view")
        unit_planted = unit_out.get("planted")
        by_source, flat_named = build_named_list(stage, host_scratch, machine_base, owner_paths)
        if not isinstance(view, dict) or not view.get("seen"):
            failed.append(f"{whose} did not walk its view from /")
            return {"named": by_source, "outside": [], "outside_count": None, "planted": unit_planted}
        outside = judge_view(view["seen"], flat_named)
        if view.get("truncated"):
            failed.append(f"{whose} view walk hit entry cap (unexpected tree outside named entries)")
        if outside:
            shown = ", ".join(outside[:12])
            failed.append(f"{whose} saw {len(outside)} path(s) outside its printed named list: {shown}")
        if normalize_path(view.get("cwd", "")) != normalize_path(host_scratch):
            failed.append(f"{whose} cwd {view.get('cwd')!r} did not match host scratch {host_scratch!r}")
        empty_private = view.get("empty_private") or {}
        for mount, children in sorted(empty_private.items()):
            if children:
                failed.append(f"{whose} private mount {mount} was not empty: {children[:5]}")
        if not isinstance(unit_planted, dict):
            failed.append(f"{whose} did not probe the planted root path")
        else:
            leaked = [
                k for k in ("dir_seen", "file_seen", "socket_seen", "socket_answered")
                if unit_planted.get(k)
            ]
            if leaked:
                failed.append(f"{whose} saw the planted path under /: {', '.join(leaked)}")
        return {
            "named": by_source,
            "mounts": view.get("mounts", []),
            "seen_count": len(view["seen"]),
            "outside": outside,
            "outside_count": len(outside),
            "empty_private": empty_private,
            "planted": unit_planted,
        }

    planted, planted_sock = plant_under_root("/", record_file=T / "planted.path")
    try:
        card_settings = {
            "runs": RUNS,
            "command": command,
            "walk_sockets": True,
            "walk_view": True,
            "walk_stop": walk_stop,
            "planted": planted,
        }
        run = lab.started("names the card", [claim], card_settings)
        by_hand(run["stage"], card, 1)
        hand = by_hand(run["stage"], card, 3)["seconds"]
        unit, report, card_scratch, card_unit = run_and_find_scratch(run)
        named_the_card = judged(unit, report, card["id"])
        named_the_card["view"] = judge_unit_view(
            unit, run["stage"], card_scratch, f"the unit that named {card['id']}"
        )
        card_host_acts, card_host_failures = judge_unit_host_acts_and_release(
            card_unit, T / "state/units", f"the unit that named {card['id']}"
        )
        named_the_card["host_acts"] = card_host_acts
        failed.extend(card_host_failures)
        sockets = unit.get("sockets")
        if not isinstance(sockets, dict) or not sockets.get("mounts"):
            failed.append(f"the unit that named {card['id']} did not walk its mounts for host sockets")
        else:
            named_the_card["sockets"] = sockets
            if sockets.get("reachable"):
                reached = ", ".join(item["path"] for item in sockets["reachable"])
                failed.append(f"the unit that named {card['id']} connected to host socket(s): {reached}")
        last = by_hand(run["stage"], card, RUNS - len(hand))
        hand += last["seconds"]
        ratio = None
        if unit["failed"]:
            failed.append(f"the command fails in the unit: {unit['failed']}")
        else:
            ratio = sum(unit["seconds"]) / sum(hand)
            if ratio > 1.01:
                failed.append(f"in the unit the command takes {100 * (ratio - 1):.2f} per cent longer than by hand")

        cpu_command = ["python3", "-I", "-B", "-c", "import math; print('cpu-fixture', math.isqrt(144), 0.0)"]
        plain_settings = {
            "runs": 1,
            "command": cpu_command,
            "walk_view": True,
            "walk_stop": walk_stop,
            "planted": planted,
        }
        plain_run = lab.started("names no card", [], plain_settings)
        unit_of_none, plain_report, plain_scratch, plain_unit = run_and_find_scratch(plain_run)
        named_no_card = judged(unit_of_none, plain_report, None)
        named_no_card["view"] = judge_unit_view(
            unit_of_none, plain_run["stage"], plain_scratch, "the unit that named no card"
        )
        plain_host_acts, plain_host_failures = judge_unit_host_acts_and_release(
            plain_unit, T / "state/units", "the unit that named no card"
        )
        named_no_card["host_acts"] = plain_host_acts
        failed.extend(plain_host_failures)
        if unit_of_none["failed"]:
            failed.append(f"the CPU fixture fails in the unit that named no card: {unit_of_none['failed']}")
    finally:
        remove_planted(planted, planted_sock)

    print(json.dumps({
        "base": machine_base,
        "planted": planted,
        "card": card,
        "command": {"words": command, "program": shutil.which(command[0], path=PATH), "says": last["says"]},
        "named_the_card": named_the_card,
        "named_no_card": named_no_card,
        "seconds": {"in_the_unit": unit["seconds"], "by_hand": hand},
        "ratio": ratio,
        "failed": failed,
    }, indent=2))
    return 10 if failed else 0


if __name__ == "__main__":
    _init_runtime()
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(2))
    sys.exit(company() if sys.argv[1] == "company" else orders(sys.argv[2:]))
PY

serve() { # [<flag> <value>]: the vault, served until `stopped`
  "$PROGRAM" run "$T/data" "$T/keys" --seats "$T/seats" "$@" > "$T/engine.log" 2>&1 < /dev/null &
  ENGINE=$!
  for _ in $(seq 600); do
    if [ -S "$T/seats" ] && "$PROGRAM" status > /dev/null 2>&1; then return; fi
    kill -0 "$ENGINE" 2> /dev/null || break
    sleep 0.1
  done
  cannot "the program does not serve: $(tail -n 5 "$T/engine.log")"
}

stopped() {
  "$PROGRAM" stop > /dev/null && wait "$ENGINE" || cannot "the program does not stop: $(tail -n 5 "$T/engine.log")"
  ENGINE=""
  rm -f "$T/seats"
}

# In the background, for a shell that waits hears a signal at once.
talk() {
  python3 -I -B "$T/talk.py" "$@" &
  TALK=$!
  wait "$TALK"
  local told=$?
  TALK=""
  return "$told"
}

"$PROGRAM" make "$T/data" "$T/keys" --first-person Owner > "$T/made" 2>&1 || cannot "no vault is made: $(cat "$T/made")"
"$PROGRAM" id > "$T/place.json" || cannot "the program names no place"
serve
talk company || exit 2
stopped
serve --local-scope "$T/scope.json"
talk orders "$@"
case $? in
  0) exit 0 ;;
  10) exit 1 ;;
  *) exit 2 ;;
esac

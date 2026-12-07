#!/usr/bin/env bash
# sandbox_run.sh: A TEST RUNS IN THE SANDBOX RUNNER INSIDE THE FENCE, AND A STEP OUTSIDE THE FENCE IS REFUSED (row
# m3-sandbox-runner-fence; M3 piece 4). Host A is the machine it runs on; it needs no second host.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/sandbox_run.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. It runs alone, in its own vault
# on A by tools/m1/lib.sh, and stops its host. It touches no trial vault. It makes a small crate in its own folder
# (a library, one test that writes a file into its working folder and reads it back, and a program `reach` that
# writes a file or opens a connection where it is told), builds its test and `reach` with cargo, and puts both in a
# run's folder. Then `<program> sandbox-run <run> <command>`: the host admits the Landlock fence with that run's folder
# (host.fence.linux_landlock_run, proved here or nothing runs), starts its own build behind it as the guest's runner,
# and the runner runs the command there. The cases, one line each:
#   1. the test runs inside the fence: exit 0, its last line "test result: ok. 1 passed", its file in the run's folder;
#   2. its receipt (exit and last line) is a row: notes.create in the vault, read back by memory.read_document_at;
#   3. a write outside the run's folder (its parent) is refused by name (os error 13, the fence's Landlock) and no
#      file is there;
#   4. a connection out (to a listener of this script on 127.0.0.1) is refused by name (os error 38, the fence's
#      system-call filter makes no socket) and the listener is reached by nobody;
#   5. a run with no fence (the process fence, which confines nothing) is refused host.fence_not_proved, and the test
#      did not run bare (its file is not made again).
# The last line: "sandbox runner: green (...)" or "sandbox runner: red (<the first answer not expected>)". --keep
# leaves the host's folder. Exit 0 green, 1 red, 2 usage.
# M3 piece: 4
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m3-sandbox-run.XXXXXX)
LISTENER=""
cleanup() { [ -n "$LISTENER" ] && kill "$LISTENER" 2>/dev/null; m1_cleanup; }
trap cleanup EXIT
RUN=$T/run

# build: M1_PROGRAM, the program of this tree (as tools/m2/idle.sh builds it), when none is named
build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

# small_crate: the crate this check makes, its test and `reach` built, both in the run's folder
small_crate() {
  local c=$T/crate
  mkdir -p "$c/src/bin" "$c/tests" "$RUN" || { WHY="could not make the crate's folders in $T"; return 1; }
  printf '[package]\nname = "fenced"\nversion = "0.1.0"\nedition = "2021"\n\n[workspace]\n' > "$c/Cargo.toml"
  printf 'pub fn kept(text: &str) -> String {\n    format!("kept: {text}")\n}\n' > "$c/src/lib.rs"
  cat > "$c/tests/inside.rs" <<'RS'
#[test]
fn writes_into_its_run_folder_and_reads_it_back() {
    std::fs::write("inside.txt", fenced::kept("a test inside the fence")).expect("a file in the run's folder");
    assert_eq!(std::fs::read_to_string("inside.txt").expect("read back"), "kept: a test inside the fence");
}
RS
  cat > "$c/src/bin/reach.rs" <<'RS'
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let tried = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["write", path] => std::fs::write(path, b"outside").map(|()| format!("wrote {path}")),
        ["connect", to] => std::net::TcpStream::connect(*to).map(|_| format!("connected to {to}")),
        _ => Ok("usage: reach write <path> | reach connect <address>".to_string()),
    };
    match tried {
        Ok(done) => println!("reached: {done}"),
        Err(e) => {
            println!("refused: {e}");
            std::process::exit(1);
        }
    }
}
RS
  ( cd "$c" && PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=$c/target cargo build -q --offline --bins && \
    PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=$c/target cargo test -q --offline --no-run --message-format=json ) > "$T/crate.json" 2> "$T/crate.err" \
    || { WHY="the small crate does not build: $(grep -m1 -E '^error' "$T/crate.err" | cut -c1-200)"; return 1; }
  local test
  test=$(python3 -I -c 'import json, sys
for line in open(sys.argv[1]):
    try: m = json.loads(line)
    except ValueError: continue
    if m.get("reason") == "compiler-artifact" and m.get("target", {}).get("name") == "inside" and m.get("executable"): print(m["executable"])' "$T/crate.json" | tail -1)
  [ -n "$test" ] && [ -x "$test" ] || { WHY="cargo built no test program of tests/inside.rs: $(first "$T/crate.err")"; return 1; }
  cp "$test" "$RUN/inside" && cp "$c/target/debug/reach" "$RUN/reach" || { WHY="could not put the test and reach in the run's folder"; return 1; }
}

# fenced <name> <args...>: one sandbox-run; its line in $T/<name>.json, its exit in RC
RC=0
fenced() {
  local name=$1; shift
  ( cd "$T" && timeout 900 "$M1_PROGRAM" sandbox-run "$@" ) > "$T/$name.json" 2> "$T/$name.err"; RC=$?
}
field() { python3 -I -c 'import json, sys; v = json.load(open(sys.argv[1])).get(sys.argv[2]); print(v if isinstance(v, str) else json.dumps(v))' "$1" "$2" 2>/dev/null; }

case_inside() {
  fenced inside "$RUN" inside
  [ "$RC" = 0 ] || { WHY="sandbox-run of the test exited $RC: $(first "$T/inside.err" "$T/inside.json")"; return 1; }
  local fence exit last
  fence=$(field "$T/inside.json" fence); exit=$(field "$T/inside.json" exit); last=$(field "$T/inside.json" last)
  [ "$fence" = host.fence.linux_landlock_run ] || { WHY="the test ran behind ${fence:-no fence}, not host.fence.linux_landlock_run: $(first "$T/inside.json")"; return 1; }
  [ "$exit" = 0 ] && [[ "$last" == "test result: ok. 1 passed"* ]] \
    || { WHY="the test inside the fence did not pass: exit $exit, last line: $last"; return 1; }
  [ "$(cat "$RUN/inside.txt" 2>/dev/null)" = "kept: a test inside the fence" ] || { WHY="the test's file is not in the run's folder"; return 1; }
  RECEIPT="exit $exit; last line: $last"
  echo "case 1, the test inside the fence: green (behind $fence, $RECEIPT; its file is in the run's folder)"
}

case_row() {
  need_a && need_pack notes || return 1
  a_note "sandbox receipt" "sandbox-run inside: $RECEIPT" || return 1
  local note=${NOTE//\"/}
  ask "memory.read_document_at the receipt's note" "$T/receipt.read" oa call memory.read_document_at --place "$PLACE" \
    "{\"document\":{\"entity\":\"$note\",\"fork\":null},\"at\":null}" || return 1
  grep -qF "sandbox-run inside: $RECEIPT" "$T/receipt.read" \
    || { WHY="the receipt's note read back does not hold the receipt: $(first "$T/receipt.read")"; return 1; }
  echo "case 2, the receipt is a row: green (the note ${note:0:12} in the vault, read back: $RECEIPT)"
}

case_write_outside() {
  local outside=$T/outside.txt
  fenced write "$RUN" reach write "$outside"
  local exit last
  exit=$(field "$T/write.json" exit); last=$(field "$T/write.json" last)
  [ "$RC" = 0 ] && [ "$exit" = 1 ] && [[ "$last" == "refused: "*"(os error 13)" ]] \
    || { WHY="a write outside the run's folder was not refused by the fence: exit $RC/$exit, last line: $last $(first "$T/write.err")"; return 1; }
  [ ! -e "$outside" ] || { WHY="a write outside the run's folder left $outside on the disk"; return 1; }
  echo "case 3, a write outside the run's folder: refused (by the fence's Landlock: $last; no file outside)"
}

case_connect_out() {
  local port
  port=$(python3 -I -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
  python3 -I -c 'import socket, sys
s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(("127.0.0.1", int(sys.argv[1]))); s.listen(4)
c, _ = s.accept(); open(sys.argv[2], "w").write("reached")' "$port" "$T/listener.reached" > /dev/null 2>&1 & LISTENER=$!
  sleep 0.5
  fenced connect "$RUN" reach connect "127.0.0.1:$port"
  local exit last
  exit=$(field "$T/connect.json" exit); last=$(field "$T/connect.json" last)
  [ "$RC" = 0 ] && [ "$exit" = 1 ] && [[ "$last" == "refused: "*"(os error 38)" ]] \
    || { WHY="a connection out was not refused by the fence: exit $RC/$exit, last line: $last $(first "$T/connect.err")"; return 1; }
  sleep 0.2
  [ ! -e "$T/listener.reached" ] || { WHY="the listener on 127.0.0.1:$port was reached from inside the fence"; return 1; }
  echo "case 4, a connection out: refused (by the fence's system-call filter: $last; the listener on 127.0.0.1 reached by nobody)"
}

case_no_fence() {
  rm -f "$RUN/inside.txt"
  fenced bare --fence process "$RUN" inside
  local word
  word=$(field "$T/bare.json" refused)
  [ "$RC" = 3 ] && [ "$word" = host.fence_not_proved ] \
    || { WHY="a run with no fence that confines was not refused host.fence_not_proved: exit $RC, $(first "$T/bare.json" "$T/bare.err")"; return 1; }
  [ ! -e "$RUN/inside.txt" ] || { WHY="the test ran bare: its file is in the run's folder again"; return 1; }
  echo "case 5, a run with no fence: refused ($word; the test did not run bare)"
}

sandbox_run() {
  build && small_crate || return 1
  case_inside && case_row && case_write_outside && case_connect_out && case_no_fence
}

if sandbox_run; then echo "sandbox runner: green (a test ran inside the fence with its receipt; a write outside and a connection out were refused)"; exit 0
else echo "sandbox runner: red (${WHY:-no answer})"; exit 1; fi

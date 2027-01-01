//! Exercise the qualification script's judges against temporary files and socket
//! pairs. No service manager, privileged mounts or physical card are involved.
use host_job_unit::MACHINE_BASE;
use std::path::Path;
use std::process::Command;

#[test]
fn qualification_requires_a_closed_view_and_independent_release_evidence() {
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../home/tests/train_order_on_a_card.sh");
    assert!(
        Command::new("bash")
            .arg("-n")
            .arg(&script)
            .status()
            .unwrap()
            .success()
    );
    // Keep AF_UNIX paths below sockaddr_un.sun_path even with macOS's long TMPDIR.
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let output = Command::new("python3")
        .args(["-I", "-B", "-c", CHECK])
        .arg(script)
        .arg(dir.path())
        .args(
            MACHINE_BASE
                .iter()
                .flat_map(|entry| [entry.path, entry.needed_by]),
        )
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

const CHECK: &str = r#"
import os, socket, stat, sys, types
from pathlib import Path

script = Path(sys.argv[1]).read_text()
work = Path(sys.argv[2])
base = [dict(path=p, needed_by=why) for p, why in zip(sys.argv[3::2], sys.argv[4::2])]

def load(name):
    source = script.split(f'''cat > "$T/{name}.py" <<'PY'\n''', 1)[1].split("\nPY\n", 1)[0]
    module = types.ModuleType(name)
    exec(compile(source, name + ".py", "exec"), module.__dict__)
    return module

prove, talk = load("prove"), load("talk")
for token in ('/proc/self/mountinfo', 'S_ISSOCK', 'AF_UNIX', '.connect(',
              '"walk_sockets": True', 'sockets.get("reachable")', 'failed.append(',
              'oneiron("unit-base")', '"base": machine_base', 'card_settings', 'plain_settings',
              'judge_view(view["seen"], flat_named)', 'machine.unit_readable_paths',
              'owner_readable_paths', 'plant_under_root("/"', 'remove_planted(planted, planted_sock)',
              'planted.path', '/oneiron-planted-*'):
    assert token in script, token
for kind in ("ok", "fail"):
    for suffix in ("path", "service"):
        assert f"$unit-record-{kind}.{suffix}" in script
assert script.count('"walk_view": True') >= 2
assert script.count('judge_unit_host_acts_and_release(') >= 3

live, empty = work / "live", work / "empty"
(live / "a-new-daemon").mkdir(parents=True)
empty.mkdir()
stream = str(live / "a-new-daemon/sock")
datagram, dead, link = map(lambda name: str(live / name), ("dgram.sock", "dead.sock", "link"))
with socket.socket(socket.AF_UNIX) as s, socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as d:
    s.bind(stream)
    s.listen(4)
    d.bind(datagram)
    os.symlink(stream, link)
    with socket.socket(socket.AF_UNIX) as closed:
        closed.bind(dead)
    report = prove.audit_sockets([str(live)])
    assert {item["path"] for item in report["seen"]} == {stream, datagram, dead, link}, report
    assert {item["path"] for item in report["reachable"]} == {stream, datagram, link}, report
report = prove.audit_sockets([str(empty)])
assert report["seen"] == report["reachable"] == []

record = work / "planted.path"
planted, sock = talk.plant_under_root(str(empty), record_file=record)
try:
    folder = Path(planted["dir"])
    assert folder.parent == empty and folder.name.startswith("oneiron-planted-")
    assert record.read_text().strip() == str(folder)
    assert stat.S_ISSOCK(os.lstat(planted["socket"]).st_mode)
    for key in ("file", "socket"):
        assert stat.S_IMODE(os.stat(planted[key]).st_mode) == 0o666
    absent = {key: str(work / "absent" / key) for key in planted}
    for paths, visible in ((planted, True), (absent, False)):
        report = prove.probe_planted(paths)
        for key in ("dir_seen", "file_seen", "socket_seen", "socket_answered"):
            assert report[key] is visible, report
finally:
    talk.remove_planted(planted, sock)
assert not folder.exists()

def touch(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("ok\n")

for prefix, owner in [("home/oneiron-card.test", []), ("srv/unit-run", ["/opt/owner-shared"])]:
    root = work / prefix.split("/")[0]
    stage, scratch = root / prefix / "mirror/train/spec1", root / prefix / "disk/scratch/attempt1"
    for name in ("usr/bin", "bin", "sbin", "lib", "lib64", "proc", "sys", "dev/shm", "run", "var/run"):
        (root / name).mkdir(parents=True)
    for file in ("etc/ld.so.cache", "etc/localtime", "etc/nsswitch.conf"):
        touch(root / file)
    for file in ("start", "run/rows.jsonl", "run/settings.json", "run/scripts/prove.py"):
        touch(stage / file)
    touch(scratch / "told.safetensors")
    (scratch / "cuda-cache").mkdir()
    if owner:
        touch(root / "opt/owner-shared/weights.bin")
    sources, flat = talk.build_named_list(str(stage), str(scratch), base, owner)
    assert sources["owner"] == owner and set(owner) <= set(flat)
    named = ["/" + os.path.relpath(p, root) for p in talk.order_named_entries(stage, scratch)]
    named += ["/dev", "/run", "/var/run", "/dev/shm", "/proc", "/sys"] + [e["path"] for e in base]
    assert sources["order"] == talk.order_named_entries(stage, scratch)
    paths = {"/" + os.path.relpath(p, root) for p in sources["order"]}
    assert set(named) == paths | set(sources["device"] + sources["kernel"] + sources["base"])
    stop = [e["path"] for e in base if (root / e["path"][1:]).is_dir()] + ["/dev", "/proc", "/sys"]
    def walk():
        return prove.walk_view(str(root), stop_dirs=stop + owner, mountinfo=None)
    clean = walk()
    assert talk.judge_view(clean["seen"], named + owner) == [], clean
    assert clean["empty_private"] == {"/run": [], "/var/run": [], "/dev/shm": []}
    if owner:
        assert owner[0] not in talk.build_named_list(str(stage), str(scratch), base)[1]
        assert owner[0] in talk.judge_view(clean["seen"], named)
        touch(root / "opt/unnamed-secret")
        assert talk.judge_view(walk()["seen"], named + owner) == ["/opt/unnamed-secret"]
    extras = ["etc/shadow", "home/other-user", "data/app/tmp/worker.sock",
              prefix + "/mirror/unpinned.txt", prefix + "/disk/scratch/other-order"]
    if owner:
        extras.append("opt/unnamed-secret")
    for path in extras:
        touch(root / path)
    outside = talk.judge_view(walk()["seen"], named + owner)
    assert {"/" + path for path in extras + ["data"]} <= set(outside), outside
try:
    talk.judge_view(["/anything"], ["/"])
    raise AssertionError("allowing the whole root must fail")
except ValueError:
    pass

ok = dict(LoadState="loaded", ActiveState="inactive", Result="success", ExecMainCode="1", ExecMainStatus="0")
idle = dict(ok, ExecMainCode="0")
missing = dict(idle, LoadState="not-found")
failed = dict(ok, ActiveState="failed", Result="exit-code", ExecMainStatus="226")
for label, key, invocation in [("card", "01"+"aa"*32, "1a"*16), ("plain", "01"+"bb"*32, "2b"*16)]:
    unit = "oneiron-job-" + key
    release = "01" + invocation + "0"*32
    main = dict(ok, ExecStopPost="", InvocationID=invocation)
    def judge(name, recorded=release, ended=release, service=main, recorder=ok, other=idle, cutoff=idle):
        directory = work / (label + "-" + name)
        directory.mkdir()
        if ended is not None:
            (directory / (key + ".end")).write_text(
                f"oneiron-job-end 1\nkey {key}\nunit {unit.encode().hex()}\n"
                f"start 1000\nempty 2000\ncause exited\nexit 0\nrelease {ended}\n")
        if recorded is not None:
            (directory / (unit + ".release")).write_text(
                f"{recorded}\nresult success\ncode exited\nstatus 0\nrecorded_ms 2001\n")
        states = {unit+".service": service, unit+"-record-ok.service": recorder,
                  unit+"-record-fail.service": other, unit+"-cutoff.service": cutoff}
        info, failures = talk.judge_unit_host_acts_and_release(
            unit, directory, label, show_fn=lambda name, props: states[name])
        assert info["ok"] is (name == "ok") and bool(failures) == (name != "ok"), (name, failures)
        return failures
    judge("ok")
    old = dict(main, ActiveState="failed", Result="exit-code",
               ExecStopPost="{ path=/bin/sh ; argv[]=/bin/sh /tmp/u.record.sh ; code=exited ; status=226/NAMESPACE }")
    fails = judge("old", None, service=old, recorder=missing, other=missing, cutoff=missing)
    assert any("226" in f or "ExecStopPost" in f for f in fails) and any(".release" in f for f in fails)
    for i, recorder in enumerate((failed, None, missing, idle, dict(ok, ExecMainStatus=""))):
        judge(f"recorder-{i}", recorder=recorder)
    for i, line in enumerate((None, release.upper(), "01abcd", "", "01"+"ff"*16+"0"*32)):
        judge(f"release-{i}", recorded=line)
    judge("cutoff", cutoff=dict(failed, ExecMainStatus="1"))
    judge("missing-end", ended=None)
"#;

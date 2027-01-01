//! A delivery manifest must pin exactly the bytes the scanner approved.
use proofs_host::kit::{
    Kit, Reply, TREE, artifact, cases, hex, list, names_in, put, python, sha256,
};
use proofs_host::program::{Seat, text, world};
use serde_json::{Value, json};
use std::fs;
use std::process::Command;

const HIT: &str = "PLUM-7731";
const REST: &str = "held:7:refused:5";
/// The scanner on descriptor 7 replaces `s-swap.txt` at its original path after scanning it.
const LAUNCH: &str = r#"
import base64, json, os, socket, sys
revision, folder, *piece = sys.argv[1:]
ours, theirs = socket.socketpair()
if os.fork() == 0:
    theirs.close(); os.closerange(0, 3)
    with ours.makefile('rw') as pipe, open(folder + '/scanned', 'w') as log:
        for line in pipe if revision else ():
            data = base64.b64decode(json.loads(line)['data'])
            print(data.hex(), file=log, flush=True)
            if data == b'the bytes scanned\n':
                open(folder + '/outbox/s-swap.txt', 'w').write('REPLACED after the scan')
            hit = b'PLUM-7731' in data
            print(json.dumps({'verdict':'hit' if hit else 'clean', 'revision':revision}), file=pipe, flush=True)
    os._exit(0)
ours.close(); os.dup2(theirs.fileno(), 7)
os.execv(sys.executable, [sys.executable, *piece])
"#;
const FILES: &str = r#"
import os, struct, sys, zipfile, zlib
os.chdir(sys.argv[1]); hit = 'PLUM-7731'
def put(name, data): open(name, 'wb').write(data if isinstance(data, bytes) else data.encode())
def png(name, width, height):
    chunk = lambda kind, data: struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
    rows = b''.join(b'\0' + bytes((x * 7 + y) % 256 for x in range(width * 3)) for y in range(height))
    head = struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0)
    put(name, b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', head) + chunk(b'IDAT', zlib.compress(rows)) + chunk(b'IEND', b''))
def pack(name, member, data, comment=b'', note=b''):
    with zipfile.ZipFile(name, 'w') as made:
        info = zipfile.ZipInfo(member); info.comment = note; made.writestr(info, data); made.comment = comment
def office(name, *runs):
    pack(name, 'word/document.xml', '<w:document>%s</w:document>' % ''.join('<w:t>%s</w:t>' % run for run in runs))
png('a-chart.png', 4, 4); put('a-chart.png.caption', 'Monthly chart\nnot sent: ' + hit)
put('b-notes.txt', 'Water the beds at dawn.\n')
png('c-tall.png', 3, 14); put('c-tall.png.caption', 'Tall receipt\n')
put(hit + '.txt', 'a plain list'); png('f-photo.png', 2, 2); put('f-photo.png.caption', hit + ' at the gate')
put('g-plan.txt', 'The plan: ' + hit); office('h-split.docx', 'PLU', 'M-77', '31')
pack('i-comments.zip', 'rakes.txt', 'two', comment=hit.encode()); pack('j-member.zip', 'hoes.txt', 'three', note=hit.encode())
put('t-wide.txt', hit.encode('utf-16'))
os.symlink('/etc/hostname', 'm-link.txt'); put('n-empty.txt', ''); put('o-fake.png', 'words')
os.mkdir('q-folder'); put('r-broken.zip', b'PK\x03\x04 no archive'); put('s-swap.txt', 'the bytes scanned\n')
"#;
const ROWS: &str = r#"
import struct, sys, zlib
for line in sys.stdin:
    png, at, data = bytes.fromhex(line), 8, b''
    while at < len(png):
        size, kind = struct.unpack('>I4s', png[at:at + 8])
        data += png[at + 8:at + 8 + size] if kind == b'IDAT' else b''; at += 12 + size
    sys.stdout.buffer.write(zlib.decompress(data))
"#;

fn scanned(kit: &Kit, piece: &Command, frame: &Value, revision: &str, answers: &[&str]) -> Reply {
    let mut command = Command::new("/usr/bin/python3");
    command.current_dir(TREE).env_clear();
    command.args(["-I", "-c", LAUNCH, revision]);
    command.arg(kit.machine.folder()).args(piece.get_args());
    for (name, value) in piece.get_envs() {
        command.env(name, value.unwrap());
    }
    let release = frame["revision"].to_string();
    let answer = |ask: usize| format!("{}\n", answers.get(ask).copied().unwrap_or(&release));
    let reply = kit.heard(command, frame, answer);
    assert!(!format!("{reply:?}").contains(HIT));
    reply
}

#[test]
fn kit_piece() {
    let kit = Kit::new("outbox", &["notes", "talk", "artifacts"]);
    let [lead, other] = ["lead", "other"].map(|label| kit.member_seat(label));
    let room = kit.room(&[&lead, &other]);
    let transfer = world();
    kit.member_at(&lead, &transfer);
    let root = kit.file("outbox");
    fs::create_dir(&root).unwrap();
    python(FILES, &[root.to_str().unwrap()], b"");
    let profile = json!({"outbox_root":root, "transfer_place":transfer, "scanner_fd":7});
    let posted = |by: &Seat, words: &str| {
        let turn = kit.post(&room, words, json!([]));
        let turn = kit.by(by, "talk.turn.post", turn);
        let about = json!({"note":"answer-41", "pin":{"answer":41, "edit":3}});
        let settings = json!({"phone":{"policy_revision":"policy-7", "outbox_items":10}});
        let input = json!({"binding":{"phone":"ann-phone"}, "turn":turn["turn"], "request":"request-17",
            "digest":sha256(words.as_bytes()), "mode":"automatic", "status":"success"});
        kit.frame(&lead, &room, "after", &about, settings, input)
    };

    let scan = |frame: &Value, revision: &str, answers: &[&str]| {
        let piece = kit.command(&lead, "preflight", &profile);
        scanned(&kit, &piece, frame, revision, answers)
    };
    let run = |frame: &Value| scan(frame, "policy-7", &[]);
    let transferred = |verb: &str, args: Value| kit.by_at(&lead, &transfer, verb, args);
    let stored = || {
        let files = transferred("artifacts.list", json!({"after":null,"count":100}));
        let mut names: Vec<_> = list(&files)
            .iter()
            .map(|file| text(&file["name"]).to_owned())
            .collect();
        names.sort();
        names
    };
    let words = "The beds are watered.";
    let frame = posted(&lead, words);
    let moded = |mode: Value| put(&frame, "/input/mode", mode);

    let theirs = posted(&other, "Not the lead.");
    let tainted = posted(&lead, &format!("It leaks {HIT}"));
    run(&theirs).because("refused", "turn.wrong_author");
    run(&tainted).because("refused", "turn.held");
    for [pointer, value, reason] in cases(
        json!([["/input/status", "failed", "turn.not_success"], ["/phase", "before", "phase.before"],
        ["/input/digest", "0".repeat(64), "turn.digest_mismatch"], ["/input/mode", {"photo":"../outside.txt"}, "input.invalid_name"],
        ["/input/mode", {"document":"/etc/hostname"}, "input.invalid_name"], ["/input/mode", {"photo":"b-notes.txt"}, "input.not_photo"]]),
    ) {
        let reply = run(&put(&frame, text(&pointer), value));
        assert_eq!(reply.because("refused", text(&reason)).gos, 0);
    }
    // A missing or stale scanner blocks the entire plan.
    scan(&frame, "", &[]).because("waiting", "scanner.no_answer");
    scan(&frame, "policy-6", &[]).because("waiting", "scanner.stale_revision");
    let before = names_in(&root);
    let dry =
        run(&moded(json!("dry"))).because("waiting", &format!("dry:planned:6:waiting:0:{REST}"));
    assert_eq!((dry.gos, names_in(&root)), (0, before));

    let scanned = fs::read_to_string(kit.file("scanned")).unwrap();
    for unit in ["PLUM-7731.txt", "PLUM-7731 at the gate", HIT] {
        let read = scanned.lines().any(|line| line == hex(unit.as_bytes()));
        assert!(read, "{unit}");
    }
    assert!(!scanned.contains(&hex(b"not sent")));
    let moved = scan(&frame, "policy-7", &["{\"answer\":41,\"edit\":4}"]);
    assert_eq!(moved.because("waiting", "control.revision_moved").gos, 1);
    assert!(stored().is_empty());

    // An interrupted batch leaves private pins without a delivery.
    let pin = r#"{ "edit" : 3, "answer" : 41 }"#;
    fs::write(root.join("s-swap.txt"), "the bytes scanned\n").unwrap();
    scan(&frame, "policy-7", &[pin, pin, "stop"]).because("unknown", "control.stop");
    assert_eq!(stored(), ["a-chart.png", "b-notes.txt"]);

    fs::write(root.join("s-swap.txt"), "the bytes scanned\n").unwrap();
    let all = run(&frame).because("done", &format!("planned:6:waiting:0:{REST}"));
    assert_eq!(all.gos, 7);

    let read = |pin: &Value| -> Vec<u8> {
        let whole = json!({"artifact":artifact(&pin["artifact"]),
            "version":pin["version"], "from":0, "len":null});
        let mut file = transferred("artifacts.read", whole);
        serde_json::from_value(file["bytes"].take()).unwrap()
    };
    let manifest = |reply: &Reply| {
        let [pin] = list(&reply.refs) else {
            panic!("expected one delivery: {reply:?}")
        };
        serde_json::from_slice::<Value>(&read(pin)).unwrap()
    };
    let delivery = manifest(&all);
    for field in ["binding", "turn", "request", "digest"] {
        assert_eq!(delivery[field], frame["input"][field]);
    }
    let files = list(&delivery["files"]);
    let scanned = fs::read_to_string(kit.file("scanned")).unwrap();
    let bytes: Vec<_> = files.iter().map(&read).collect();
    assert!(bytes.iter().all(|bytes| scanned.contains(&hex(bytes))));
    let of = |field: &str| -> Vec<_> { files.iter().map(|file| file[field].clone()).collect() };
    assert_eq!(
        of("caption"),
        ["Monthly chart", "", "Tall receipt", "", "", ""]
    );
    assert_eq!(
        of("kind")[1..],
        ["document", "photo", "photo", "photo", "document"]
    );
    assert_eq!(bytes[0], fs::read(root.join("a-chart.png")).unwrap());
    assert_eq!(bytes[5], b"the bytes scanned\n");
    assert_eq!(
        fs::read(root.join("s-swap.txt")).unwrap(),
        b"REPLACED after the scan"
    );
    // The panels must reproduce every row of the original image in order.
    let tall = fs::read(root.join("c-tall.png")).unwrap();
    let panels: String = bytes[2..5].iter().map(|panel| hex(panel) + "\n").collect();
    assert_eq!(
        python(ROWS, &[], panels.as_bytes()),
        python(ROWS, &[], hex(&tall).as_bytes())
    );

    // An explicitly named document is delivered whole, even if a batch would split it.
    let four = run(&put(&frame, "/settings/phone/outbox_items", json!(4)));
    four.because("done", &format!("planned:2:waiting:2:{REST}"));
    let whole = run(&moded(json!({"document":"c-tall.png"}))).is("done");
    assert_eq!(read(&manifest(&whole)["files"][0]), tall);

    assert!(stored().iter().all(|name| !name.contains(HIT)));
}

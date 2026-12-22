//! The kit's outbox: from one completed answer of the lead's, the private, immutable delivery manifest of
//! the files beside it. Each file is read once and scanned whole; a pin holds the very bytes scanned; one
//! hit holds a file back and is never quoted; and nothing is stored without its own release.
use proofs_host::kit::{
    Kit, Reply, TREE, artifact, cases, hex, list, names_in, put, python, sha256,
};
use proofs_host::program::{Seat, text, world};
use serde_json::{Value, json};
use std::fs;
use std::process::Command;

const HIT: &str = "PLUM-7731";
/// What a run says of the files it holds back and refuses.
const REST: &str = "held:7:refused:5";
/// Starts the piece with a scanner on descriptor 7: it writes down all it reads, and once it has scanned
/// the file `s-swap.txt` another stands at its name.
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
/// The outbox: what is clean, what hides a hit, and what is no file to send.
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
/// The rows of the PNGs whose hex stands on each line, one after another.
const ROWS: &str = r#"
import struct, sys, zlib
for line in sys.stdin:
    png, at, data = bytes.fromhex(line), 8, b''
    while at < len(png):
        size, kind = struct.unpack('>I4s', png[at:at + 8])
        data += png[at + 8:at + 8 + size] if kind == b'IDAT' else b''; at += 12 + size
    sys.stdout.buffer.write(zlib.decompress(data))
"#;

struct Desk {
    kit: Kit,
    lead: Seat,
    room: Value,
    transfer: Value,
    profile: Value,
}

impl Desk {
    /// The frame about a turn of these words that a seat posted, in a mode.
    fn frame(&self, by: &Seat, words: &str, mode: Value) -> Value {
        let turn = self.kit.post(&self.room, words, json!([]));
        let turn = self.kit.by(by, "talk.turn.post", turn);
        let about = json!({"note":"answer-41", "pin":{"answer":41, "edit":3}});
        let settings = json!({"phone":{"policy_revision":"policy-7", "outbox_items":10}});
        let input = json!({"binding":{"phone":"ann-phone"}, "turn":turn["turn"], "request":"request-17",
            "digest":sha256(words.as_bytes()), "mode":mode, "status":"success"});
        self.kit
            .frame(&self.lead, &self.room, "after", &about, settings, input)
    }

    /// One run with a scanner of this policy revision, none answering when it is empty.
    fn scanned(&self, frame: &Value, revision: &str, answers: &[&str]) -> Reply {
        let piece = self.kit.command(&self.lead, "preflight", &self.profile);
        let mut command = Command::new("/usr/bin/python3");
        command.current_dir(TREE).env_clear();
        command.args(["-I", "-c", LAUNCH, revision]);
        command
            .arg(self.kit.machine.folder())
            .args(piece.get_args());
        for (name, value) in piece.get_envs() {
            command.env(name, value.unwrap());
        }
        let release = frame["revision"].to_string();
        let answer = |ask| format!("{}\n", answers.get(ask).unwrap_or(&&*release));
        let reply = self.kit.heard(command, frame, answer);
        assert!(!format!("{reply:?}").contains(HIT));
        reply
    }

    fn run(&self, frame: &Value) -> Reply {
        self.scanned(frame, "policy-7", &[])
    }

    /// The bytes of a pinned version.
    fn read(&self, pin: &Value) -> Vec<u8> {
        let whole = json!({"artifact":artifact(&pin["artifact"]),
            "version":pin["version"], "from":0, "len":null});
        let read = (self.kit).by_at(&self.lead, &self.transfer, "artifacts.read", whole);
        serde_json::from_value(read["bytes"].clone()).unwrap()
    }

    /// The delivery a run answered, by its one pin.
    fn delivery(&self, reply: &Reply) -> Value {
        assert_eq!(reply.refs.as_array().unwrap().len(), 1);
        serde_json::from_slice(&self.read(&reply.refs[0])).unwrap()
    }

    /// The names of the files at the transfer place, in order.
    fn stored(&self) -> Vec<String> {
        let all = json!({"after":null, "count":100});
        let files = (self.kit).by_at(&self.lead, &self.transfer, "artifacts.list", all);
        let names = list(&files)
            .iter()
            .map(|file| text(&file["name"]).to_owned());
        let mut names: Vec<_> = names.collect();
        names.sort();
        names
    }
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
    let desk = Desk {
        kit,
        lead,
        room,
        transfer,
        profile,
    };
    let words = "The beds are watered.";
    let frame = desk.frame(&desk.lead, words, json!("automatic"));
    let moded = |mode: Value| put(&frame, "/input/mode", mode);

    // Only the lead's own finished turn, by its words' digest, has a delivery; nothing is read before.
    let theirs = desk.frame(&other, "Not the lead.", json!("automatic"));
    let tainted = desk.frame(&desk.lead, &format!("It leaks {HIT}"), json!("automatic"));
    desk.run(&theirs).because("refused", "turn.wrong_author");
    desk.run(&tainted).because("refused", "turn.held");
    for [pointer, value, reason] in cases(
        json!([["/input/status", "failed", "turn.not_success"], ["/phase", "before", "phase.before"],
        ["/input/digest", "0".repeat(64), "turn.digest_mismatch"], ["/input/mode", {"photo":"../outside.txt"}, "input.invalid_name"],
        ["/input/mode", {"document":"/etc/hostname"}, "input.invalid_name"], ["/input/mode", {"photo":"b-notes.txt"}, "input.not_photo"]]),
    ) {
        let reply = desk.run(&put(&frame, text(&pointer), value));
        assert_eq!(reply.because("refused", text(&reason)).gos, 0);
    }
    // A scanner that ends or answers for another policy holds the whole plan; a dry plan writes nothing.
    desk.scanned(&frame, "", &[])
        .because("waiting", "scanner.no_answer");
    desk.scanned(&frame, "policy-6", &[])
        .because("waiting", "scanner.stale_revision");
    let before = names_in(&root);
    let dry = desk
        .run(&moded(json!("dry")))
        .because("waiting", &format!("dry:planned:6:waiting:0:{REST}"));
    assert_eq!((dry.gos, names_in(&root)), (0, before));
    // Every place a hit can hide was read, but not the part of a caption that is never sent.
    let scanned = fs::read_to_string(desk.kit.file("scanned")).unwrap();
    for unit in ["PLUM-7731.txt", "PLUM-7731 at the gate", HIT] {
        let read = scanned.lines().any(|line| line == hex(unit.as_bytes()));
        assert!(read, "{unit}");
    }
    assert!(!scanned.contains(&hex(b"not sent")));
    let moved = desk.scanned(&frame, "policy-7", &["{\"answer\":41,\"edit\":4}"]);
    assert_eq!(moved.because("waiting", "control.revision_moved").gos, 1);
    assert!(desk.stored().is_empty());

    // Stopped after two parts they stay private pins, and there is no delivery.
    let pin = r#"{ "edit" : 3, "answer" : 41 }"#;
    fs::write(root.join("s-swap.txt"), "the bytes scanned\n").unwrap();
    desk.scanned(&frame, "policy-7", &[pin, pin, "stop"])
        .because("unknown", "control.stop");
    assert_eq!(desk.stored(), ["a-chart.png", "b-notes.txt"]);
    // The whole batch in the order of its names, a tall photo as its panels: each pin holds the bytes that
    // were scanned, whatever stands at the name by then.
    fs::write(root.join("s-swap.txt"), "the bytes scanned\n").unwrap();
    let all = desk
        .run(&frame)
        .because("done", &format!("planned:6:waiting:0:{REST}"));
    assert_eq!(all.gos, 7);
    let delivery = desk.delivery(&all);
    for field in ["binding", "turn", "request", "digest"] {
        assert_eq!(delivery[field], frame["input"][field]);
    }
    let files = delivery["files"].as_array().unwrap();
    let scanned = fs::read_to_string(desk.kit.file("scanned")).unwrap();
    let bytes: Vec<_> = files.iter().map(|file| desk.read(file)).collect();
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
    // The panels hold the photo's every row, top-down.
    let tall = fs::read(root.join("c-tall.png")).unwrap();
    let panels: String = bytes[2..5].iter().map(|panel| hex(panel) + "\n").collect();
    assert_eq!(
        python(ROWS, &[], panels.as_bytes()),
        python(ROWS, &[], hex(&tall).as_bytes())
    );

    // A batch takes what fits; a file sent by its name goes whole.
    let four = desk.run(&put(&frame, "/settings/phone/outbox_items", json!(4)));
    four.because("done", &format!("planned:2:waiting:2:{REST}"));
    let whole = desk
        .run(&moded(json!({"document":"c-tall.png"})))
        .is("done");
    assert_eq!(desk.read(&desk.delivery(&whole)["files"][0]), tall);
    // No row of the vault holds the hit but the turn that said it.
    assert!(desk.stored().iter().all(|name| !name.contains(HIT)));
}

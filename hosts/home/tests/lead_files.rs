//! A proved caller, the walked Program forms, and the actual local port.

#[path = "../src/native/lead_files.rs"]
mod lead_files;

use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::host::Ports;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::{Access, ActInput, Callers, Declaration, FormNames, PortCall};
use host_home as _;
use lead_files::Binding;
use proofs_host::{Build, LetIn, Machine, Vault, done, refused};
use serde_json::{Value as Json, json};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Once};

const READ: Name = Name::new("program.file_read");
const FILES: Name = Name::new("program.files");
const OP: Name = Name::new("program.files.read");
const CAP: Name = Name::new("program.file_bytes");
const DOC: &str = "a private café menu";
const PINNED: &str = "first edition\r\nδ\n";
const OUTSIDE: &str = "outside the admitted set";
const TRACKED: &str = "edition [1].txt";

fn declaration(d: &Declaration) {
    let mut names = FormNames::default();
    pack_program::forms(&mut names);
    names.against(d).unwrap();
    let mut files = d
        .verbs
        .iter()
        .filter(|v| v.name.as_str().starts_with("program.file"));
    let read = files.next().unwrap();
    assert!(files.next().is_none());
    assert_eq!(read.name, READ);
    assert_eq!(read.power, READ);
    assert_eq!(read.access, Access::Read);
    assert_eq!(read.callers, Callers::HoldersOfPower);
    assert!(read.effects.is_empty());
    assert!(
        d.words
            .role_presets
            .iter()
            .all(|r| !r.powers.contains(&READ))
    );
    assert_eq!(read.ports, [PortCall::new(FILES, OP)]);
    let port = d.ports_offered.iter().find(|p| p.name == FILES).unwrap();
    assert_eq!(port.operations.len(), 1);
    assert_eq!(port.operations[0].name, OP);
    assert_eq!(port.operations[0].reach, core_pack_api::Reach::ReadOutside);
    assert!(
        d.requests
            .shapes
            .iter()
            .any(|s| s.path == "/program/files" && s.class == RequestClass::Read)
    );
    assert_eq!(
        d.keys.iter().find(|k| k.name == CAP).unwrap().default,
        Value::Int(65_536)
    );
}

fn git(tree: &Path, args: &[&str]) -> String {
    let out = proofs_host::output_of(
        Command::new("/usr/bin/git")
            .current_dir(tree)
            .env_clear()
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args([
                "-c",
                "user.name=Rin",
                "-c",
                "user.email=rin@example.invalid",
            ])
            .args(args),
    );
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().into()
}

// Move HEAD and change the worktree after the Gate sends the first request, before
// the actual adapter opens anything. Neither it nor a replace ref may affect the pin.
struct MoveHead {
    tree: PathBuf,
    once: Once,
    local: Arc<dyn OutsidePort + Send + Sync>,
}

impl OutsidePort for MoveHead {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        let wire = WireRequest::read(request).unwrap();
        assert_eq!(wire.path, "/program/files");
        assert!(wire.header.is_none() && !wire.is_look_up);
        self.once.call_once(|| {
            let mut empty = Ports::default();
            lead_files::install(&mut empty, vec![]);
            assert_eq!(empty.outside.len(), 1);
            assert!(matches!(
                empty.outside[&FILES].send(act, request),
                SendOutcome::Failed { .. }
            ));
            fs::write(self.tree.join(TRACKED), "second edition").unwrap();
            git(&self.tree, &["commit", "-qam", "second"]);
            git(&self.tree, &["replace", "HEAD^", "HEAD"]);
            fs::write(self.tree.join(TRACKED), "not committed").unwrap();
        });
        self.local.send(act, request)
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        panic!("a read makes no look-up")
    }
}

fn place(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("test.files"), &[label]))
}

fn ask(v: &mut Vault, who: &LetIn, at: Place, input: &Json) -> CallAnswer {
    let args = v
        .host()
        .forms()
        .args(&READ, &input.to_string(), None)
        .unwrap()
        .unwrap();
    v.call(
        Some(who.key),
        READ,
        ActInput {
            args,
            ..ActInput::default()
        },
        at,
    )
}

fn sees(v: &mut Vault, who: &LetIn, at: Place, input: &Json, content: &str) {
    let (output, receipt) = done(ask(v, who, at, input), &READ);
    assert_eq!(receipt.actor, Holder::person(who.person));
    let result = v.host().forms().output(&READ, &output).unwrap();
    assert_eq!(result["content"], content);
    assert_eq!(result["bytes"], content.len());
}

fn denied(v: &mut Vault, who: &LetIn, at: Place, input: &Json) {
    let why = refused(ask(v, who, at, input)).why;
    for secret in [DOC, PINNED, OUTSIDE, "second edition", "not committed"] {
        assert!(!why.contains(secret), "leaked data in refusal");
    }
}

fn cap(v: &mut Vault, bytes: i64) {
    done(
        v.set(None, CAP, Value::Int(bytes)),
        &Name::new("setting.set"),
    );
}

#[test]
fn lead_files() {
    let d = pack_program::declaration();
    declaration(&d);
    let mut v = Vault::open(Build::default().with_pack(d.clone(), pack_program::body()));
    v.install(&d);
    let p = place(b"P");
    let lead = v.let_in("Rin", None);
    let carrier = v.let_in("Jo", None);
    let resident = v.let_in("Bay", Some(p));
    let peer = v.let_in("Mo", None);
    // The power extends beyond P, the binding does not. The carrier has power but no binding.
    v.give(Holder::person(lead.person), None, &[READ], Reach::Vault);
    v.give(Holder::person(carrier.person), None, &[READ], Reach::At(p));

    let tmp = tempfile::tempdir().unwrap();
    let docs = tmp.path().join("docs");
    let section = docs.join("section");
    let page = section.join("page");
    fs::create_dir_all(&section).unwrap();
    fs::write(&page, DOC).unwrap();
    fs::write(tmp.path().join("page"), OUTSIDE).unwrap();
    fs::write(docs.join("other"), OUTSIDE).unwrap();
    fs::write(docs.join(".env"), OUTSIDE).unwrap();
    let tree = tmp.path().join("tree");
    fs::create_dir(&tree).unwrap();
    git(&tree, &["init", "-q"]);
    fs::write(tree.join(TRACKED), PINNED).unwrap();
    symlink("../page", tree.join("link")).unwrap();
    git(&tree, &["add", "."]);
    git(&tree, &["commit", "-qm", "first"]);
    let pin = git(&tree, &["rev-parse", "HEAD"]);
    fs::write(tree.join("untracked"), OUTSIDE).unwrap();

    // Reopen the same machine with its private ports, retaining the proved devices.
    let mut opening = v.machine.opening();
    opening.compiled = v.build.compiled.clone();
    opening.bodies = v.build.bodies.clone();
    opening.forms = vec![pack_program::forms];
    let actor = Holder::person(lead.person).id;
    lead_files::install(
        &mut opening.ports,
        vec![
            Binding {
                actor,
                place: p,
                alias: "manual".into(),
                root: docs.clone(),
                paths: vec!["section/page".into(), "../page".into(), ".env".into()],
                commit: None,
            },
            Binding {
                actor,
                place: p,
                alias: "edition".into(),
                root: tree.clone(),
                paths: vec![TRACKED.into(), "link".into(), "untracked".into()],
                commit: Some(pin.clone()),
            },
        ],
    );
    let slot = opening.ports.outside.get_mut(&FILES).unwrap();
    *slot = Arc::new(MoveHead {
        tree: tree.clone(),
        once: Once::new(),
        local: slot.clone(),
    });
    let spare = Machine::new();
    *v.host() = spare.open();
    *v.host() = proofs_host::open(opening);
    let forms = v.host().forms().rpc_binding(&READ).unwrap();
    assert_eq!(forms.input.as_str(), "program.form.file_read");
    assert_eq!(forms.output.as_str(), "program.form.file_result");

    let blob = |path: &str, commit: &str| json!({"alias":"edition", "path":path, "commit":commit});
    let first = blob(TRACKED, &pin);
    sees(&mut v, &lead, p, &first, PINNED);
    let later = git(&tree, &["rev-parse", "HEAD"]);
    assert_ne!(pin, later);
    assert_eq!(
        fs::read_to_string(tree.join(TRACKED)).unwrap(),
        "not committed"
    );
    for input in [
        blob(TRACKED, &later),
        blob(TRACKED, "HEAD"),
        blob("link", &pin),
        blob("untracked", &pin),
    ] {
        denied(&mut v, &lead, p, &input);
    }

    cap(&mut v, PINNED.len() as i64 - 1);
    denied(&mut v, &lead, p, &first);
    cap(&mut v, PINNED.len() as i64);
    sees(&mut v, &lead, p, &first, PINNED);
    cap(&mut v, 65_536);

    let doc = |path: &str| json!({"alias":"manual", "path":path, "commit":null});
    let read = doc("section/page");
    sees(&mut v, &lead, p, &read, DOC);
    denied(&mut v, &peer, p, &read);
    denied(&mut v, &resident, p, &read);
    denied(&mut v, &lead, place(b"Q"), &read);
    let mut spoofed = read.clone();
    spoofed["actor"] = json!(actor);
    assert!(
        v.host()
            .forms()
            .args(&READ, &spoofed.to_string(), None)
            .unwrap()
            .is_err()
    );
    denied(&mut v, &carrier, p, &read);
    let run = pack_program::forms::RunArgs {
        work: "probe".into(),
        worktree: tree.display().to_string(),
        command: "true".into(),
        expect: String::new(),
        env: vec![],
    };
    let refusal = refused(v.call_as(&lead.key, pack_program::verbs::RUN, &run, p));
    assert_eq!(refusal.word.as_str(), "grant.missing_power");
    let mut unknown = read.clone();
    unknown["alias"] = json!("unknown");
    for input in [unknown, doc("../page"), doc("other"), doc(".env")] {
        denied(&mut v, &lead, p, &input);
    }

    let fit = DOC.len() as i64;
    cap(&mut v, fit);
    sees(&mut v, &lead, p, &read, DOC);
    let bigger = format!("{DOC}é");
    fs::write(&page, &bigger).unwrap();
    assert_eq!(bigger.chars().count(), fit as usize);
    denied(&mut v, &lead, p, &read);
    cap(&mut v, fit + 2);
    sees(&mut v, &lead, p, &read, &bigger);
    cap(&mut v, fit);
    denied(&mut v, &lead, p, &read);
    cap(&mut v, 65_536);

    fs::write(&page, [0xff]).unwrap();
    denied(&mut v, &lead, p, &read);
    let outside = tmp.path().join("page");
    fs::remove_file(&page).unwrap();
    symlink(&outside, &page).unwrap();
    denied(&mut v, &lead, p, &read);
    fs::remove_file(&page).unwrap();
    fs::hard_link(&outside, &page).unwrap();
    denied(&mut v, &lead, p, &read);
    fs::remove_file(&page).unwrap();
    fs::remove_dir(&section).unwrap();
    symlink(tmp.path(), &section).unwrap();
    denied(&mut v, &lead, p, &read);
    assert_eq!(fs::read_to_string(outside).unwrap(), OUTSIDE);
    for content in [DOC, PINNED, OUTSIDE] {
        assert!(v.tables_holding(content.as_bytes()).is_empty());
    }
}

//! `program.file_read` over the local port an operator provisions for a lead: the files bound to this person at this
//! place, whole and as they stand (or stood in one commit), and nothing beside them.
#[path = "../src/native/lead_files.rs"]
mod lead_files;

use core_gate::host::Ports;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use lead_files::Binding;
use pack_program::files::FileRead;
use proofs_host::{Build, LetIn, Vault, decode, done, output_of, refused};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

const READ: Name = Name::new("program.file_read");

fn place(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("test.files"), &[label]))
}

fn git(tree: &Path, args: &[&str]) -> String {
    let author = ["-c", "user.name=T", "-c", "user.email=t@example.invalid"];
    let mut git = Command::new("/usr/bin/git");
    git.current_dir(tree)
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    proofs_host::program::said(output_of(git.args(author).args(args)))
        .trim()
        .to_string()
}

struct Desk {
    vault: Vault,
    lead: LetIn,
}

impl Desk {
    fn ask(
        &mut self,
        who: &LetIn,
        at: Place,
        alias: &str,
        path: &str,
        commit: Option<&str>,
    ) -> CallAnswer {
        let asked = FileRead {
            alias: alias.into(),
            path: path.into(),
            commit: commit.map(str::to_string),
        };
        self.vault.call_as(&who.key, READ, &asked, at)
    }

    /// The lead's read at its place: the content, or None with nothing of a file in the refusal.
    fn read(&mut self, alias: &str, path: &str, commit: Option<&str>) -> Option<String> {
        let lead = self.lead;
        match self.ask(&lead, place(b"P"), alias, path, commit) {
            CallAnswer::Done { output, .. } => Some(decode::<(String, u64)>(&output).0),
            answer => {
                assert!(!refused(answer).why.contains("private"));
                None
            }
        }
    }
}

#[test]
fn lead_files() {
    let declaration = pack_program::declaration();
    let mut vault =
        Vault::open(Build::default().with_pack(declaration.clone(), pack_program::body()));
    vault.install(&declaration);
    let [lead, carrier] = ["Rin", "Jo"].map(|name| vault.let_in(name, None));
    vault.give(Holder::person(lead.person), None, &[READ], Reach::Vault);
    vault.give(Holder::person(carrier.person), None, &[READ], Reach::Vault);

    let folder = tempfile::tempdir().unwrap();
    let (docs, tree) = (folder.path().join("docs"), folder.path().join("tree"));
    fs::create_dir_all(docs.join("section")).unwrap();
    fs::create_dir(&tree).unwrap();
    let (page, outside) = (docs.join("section/page"), folder.path().join("page"));
    for file in [&page, &outside, &docs.join("other"), &docs.join(".env")] {
        fs::write(file, "a private menu").unwrap();
    }
    fs::write(tree.join("edition.txt"), "first private edition\r\n").unwrap();
    symlink("../page", tree.join("link")).unwrap();
    git(&tree, &["init", "-q"]);
    git(&tree, &["add", "."]);
    git(&tree, &["commit", "-qm", "first"]);
    let pin = git(&tree, &["rev-parse", "HEAD"]);
    fs::write(tree.join("edition.txt"), "second private edition").unwrap();
    git(&tree, &["commit", "-qam", "second"]);
    git(&tree, &["replace", "HEAD^", "HEAD"]);

    let bound = |alias: &str, root: &Path, paths: &[&str], commit: Option<&String>| Binding {
        actor: Holder::person(lead.person).id,
        place: place(b"P"),
        alias: alias.into(),
        root: root.to_path_buf(),
        paths: paths.iter().map(|path| path.to_string()).collect(),
        commit: commit.cloned(),
    };
    let mut ports = Ports::default();
    let bindings = vec![
        bound("docs", &docs, &["section/page", "../page", ".env"], None),
        bound("tree", &tree, &["edition.txt", "link"], Some(&pin)),
    ];
    lead_files::install(&mut ports, bindings);
    vault.build.outside.append(&mut ports.outside);
    vault.reopen();
    let mut desk = Desk { vault, lead };

    // The local port requires Linux O_PATH and /proc/self/fd. It fails closed elsewhere.
    let pinned = cfg!(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ));
    let expected = |text: &str| pinned.then(|| text.to_owned());
    assert_eq!(
        desk.read("docs", "section/page", None),
        expected("a private menu")
    );
    let long = "a private menu".repeat(5_000);
    fs::write(&page, &long).unwrap();
    assert_eq!(desk.read("docs", "section/page", None), expected(&long));
    fs::write(&page, "a private menu").unwrap();
    assert_eq!(
        desk.read("tree", "edition.txt", Some(&pin)),
        expected("first private edition\r\n"),
        "the commit's own, whatever replaced it since"
    );
    for (alias, path, commit) in [
        ("docs", "../page", None),
        ("docs", "other", None),
        ("docs", ".env", None),
        ("other", "section/page", None),
        ("tree", "edition.txt", Some("HEAD")),
        ("tree", "edition.txt", None),
        ("tree", "link", Some(pin.as_str())),
    ] {
        assert_eq!(desk.read(alias, path, commit), None, "{alias} {path}");
    }
    for (who, at) in [(carrier, place(b"P")), (lead, place(b"Q"))] {
        refused(desk.ask(&who, at, "docs", "section/page", None));
    }

    // No byte over the Owner's cap, no text that is none, and no file reached over a link.
    let cap = Name::new("program.file_bytes");
    done(
        desk.vault.set(None, cap.clone(), Value::Int(13)),
        &Name::new("setting.set"),
    );
    assert_eq!(desk.read("docs", "section/page", None), None);
    done(
        desk.vault.set(None, cap, Value::Int(14)),
        &Name::new("setting.set"),
    );
    assert_eq!(
        desk.read("docs", "section/page", None),
        expected("a private menu")
    );
    let swaps: [&dyn Fn(); 3] = [
        &|| fs::write(&page, [0xff]).unwrap(),
        &|| symlink(&outside, &page).unwrap(),
        &|| fs::hard_link(&outside, &page).unwrap(),
    ];
    for swap in swaps {
        fs::remove_file(&page).unwrap();
        swap();
        assert_eq!(desk.read("docs", "section/page", None), None);
    }
}

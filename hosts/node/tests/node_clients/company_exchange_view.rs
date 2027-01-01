//! `company_view`: the week's exported learnings for one reader, projected into a folder nobody can change; an export
//! that is not approved for this reader, not whole, or not only what may leave its company gives no view at all.

use proofs_host::program::{said, with};
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SOURCE: &str = "export/approved/cedar";

#[path = "../support/readonly.rs"]
mod readonly;
use readonly::{Root, folders, mode};

fn put(path: &Path, text: &str) -> String {
    if path.try_exists().unwrap() {
        fs::remove_file(path).unwrap();
    }
    fs::write(path, text).unwrap();
    mode(path, 0o400);
    core_base::hex::encode(digest(&SHA256, text.as_bytes()).as_ref())
}

struct Export {
    home: Root,
    manifest: Value,
}

impl Export {
    fn new() -> Export {
        let home = Root::new();
        let source = home.path().join(SOURCE);
        fs::create_dir_all(source.join("weekly")).unwrap();
        fs::create_dir(home.path().join("views")).unwrap();
        mode(&home.path().join("views"), 0o700);
        put(&source.join("ASK-THE-OWNER.md"), "# cedarprivate\n");
        let entry = |kind: &str, path: &str, at: u64, text: &str| {
            let audience = if kind == "FOR" { "iris" } else { "all" };
            json!({"source": "cedar", "audience": audience, "kind": kind, "path": path, "at": at, "sha256": put(&source.join(path), text)})
        };
        let entries = json!([
            entry(
                "FOR",
                "weekly/FOR.md",
                9,
                "# Fold the map\nUse the blue crease.\n"
            ),
            entry(
                "LEARNED",
                "LEARNED.md",
                9,
                "# Unfold first\nKeep both sides dry.\n"
            ),
            entry("FAILED", "wall.md", 2, "# Tried already\nRed ink ran.\n"),
        ]);
        Export {
            home,
            manifest: json!({"reader": "iris", "week": "2026-W51", "pair": "east + west", "entries": entries}),
        }
    }

    fn seal(&self, changes: Value) {
        let home = self.home.path();
        let digest = put(
            &home.join("export/manifest.json"),
            &self.manifest.to_string(),
        );
        let approval = json!({"reader": "iris", "week": "2026-W51", "pair": "east + west", "outward_scan_ok": true, "kept_out_ok": true, "manifest_sha256": digest});
        put(
            &home.join("approval.json"),
            &with(&approval, changes).to_string(),
        );
        folders(&home.join("export"), 0o500);
        mode(home, 0o700);
    }

    fn run(&self, name: &str) -> Output {
        let home = self.home.path();
        let mut view = Command::new(env!("CARGO_BIN_EXE_company_view"));
        view.env_clear()
            .env("HOME", home)
            .current_dir(home)
            .arg(home.join("export/manifest.json"));
        view.arg(home.join("views").join(name)).output().unwrap()
    }

    fn reject_entry(mut self, change: Value) {
        let entry = &mut self.manifest["entries"][0];
        *entry = with(entry, change.clone());
        self.seal(json!({}));
        self.refused(&change.to_string());
    }

    fn refused(&self, why: &str) {
        assert!(!self.run("denied").status.success(), "{why}");
        assert_eq!(
            fs::read_dir(self.home.path().join("views"))
                .unwrap()
                .count(),
            0,
            "{why}"
        );
    }
}

fn contents(root: &Path) -> Vec<(PathBuf, String)> {
    readonly::contents(root)
        .into_iter()
        .filter_map(|(path, (kind, mode, bytes))| {
            assert_eq!(mode & 0o222, 0, "{path:?}");
            assert!(!kind.is_symlink(), "{path:?}");
            kind.is_file()
                .then(|| (path, String::from_utf8(bytes).unwrap()))
        })
        .collect()
}

#[test]
fn company_exchange_view() {
    let export = Export::new();
    export.seal(json!({}));
    said(export.run("first"));
    let view = export.home.path().join("views/first");
    let before = contents(&view);
    assert_eq!(before.len(), 4);
    assert!(
        before
            .iter()
            .all(|(_, text)| !text.contains("cedarprivate"))
    );
    let index: Value = serde_json::from_slice(&fs::read(view.join("index.json")).unwrap()).unwrap();
    let titles: Vec<&Value> = index["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| &item["title"])
        .collect();
    assert_eq!(titles, ["Tried already", "Unfold first", "Fold the map"]);
    assert_eq!(
        (&index["week"], &index["entries"][0]["failed_lines"]),
        (&json!("2026-W51"), &json!(["Red ink ran."]))
    );
    for key in ["source", "at", "path", "sha256", "kind"] {
        assert_eq!(index["entries"][2][key], export.manifest["entries"][0][key]);
    }
    assert!(
        !export.run("first").status.success(),
        "a view is never written over"
    );
    assert_eq!(contents(&view), before);
    assert!(!export.run("../views/denied").status.success());

    let mut empty = Export::new();
    empty.manifest["entries"] = json!([]);
    empty.seal(json!({}));
    said(empty.run("empty"));
    assert_eq!(contents(&empty.home.path().join("views/empty")).len(), 1);
}

#[test]
fn an_export_that_may_not_leave_gives_no_view() {
    for change in [
        json!({"reader": "fir"}),
        json!({"pair": "old"}),
        json!({"week": "2025-W51"}),
        json!({"outward_scan_ok": false}),
        json!({"kept_out_ok": false}),
        json!({"manifest_sha256": "0".repeat(64)}),
    ] {
        let export = Export::new();
        export.seal(change.clone());
        export.refused(&change.to_string());
    }
    for change in [
        json!({"audience": "fir"}),
        json!({"sha256": "1".repeat(64)}),
        json!({"kind": "ORDER"}),
        json!({"path": "weekly//FOR.md"}),
        json!({"path": "weekly/../weekly/FOR.md"}),
    ] {
        Export::new().reject_entry(change);
    }
    // A name that says what a file is for keeps it in, wherever it lies; so does a key in its text.
    let key = "# Approved title\n-----BEGIN PUBLIC KEY-----\nfixture\n-----END PUBLIC KEY-----\n";
    for (path, text) in [
        ("ASK-THE-OWNER.md", "# Title\n"),
        ("cards/PENDING.md", "# Title\n"),
        ("OwnerThread.md", "# Title\n"),
        ("bus/inbox/x.md", "# Title\n"),
        ("outbox/FOR.md", "# Title\n"),
        ("attachments/chart.md", "# Title\n"),
        ("KeyChain/backup.md", "# Title\n"),
        ("Account.md", "# Title\n"),
        (".config/x.md", "# Title\n"),
        ("weekly/FOR.md", key),
    ] {
        let export = Export::new();
        let file = export.home.path().join(SOURCE).join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        export.reject_entry(json!({"path":path, "sha256":put(&file,text)}));
    }
    let export = Export::new();
    export.seal(json!({}));
    let root = export.home.path();
    let file = format!("{SOURCE}/weekly/FOR.md");
    for (name, open, closed) in [
        ("approval.json", 0o444, 0o400),
        ("export/manifest.json", 0o600, 0o400),
        (SOURCE, 0o700, 0o500),
        (&file, 0o600, 0o400),
    ] {
        let file = root.join(name);
        mode(&file, open);
        export.refused(name);
        mode(&file, closed);
    }
    fs::hard_link(root.join(&file), root.join("alias")).unwrap();
    export.refused("a second name of the file");
    let export = Export::new();
    let (weekly, other) = (
        export.home.path().join(SOURCE).join("weekly"),
        export.home.path().join("other"),
    );
    fs::rename(&weekly, &other).unwrap();
    symlink(&other, weekly).unwrap();
    mode(&other, 0o500);
    export.seal(json!({}));
    export.refused("a link");
}

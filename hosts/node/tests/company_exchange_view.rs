//! `company_view`: the week's exported learnings for one reader, projected into a folder nobody can change; an export
//! that is not approved for this reader, not whole, or not only what may leave its company gives no view at all.

use proofs_host::program::{fed, said, with};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SOURCE: &str = "export/approved/cedar";

fn mode(path: &Path, bits: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(bits)).unwrap();
}

/// Every folder from `root` down.
fn folders(root: &Path, bits: u32) {
    mode(root, bits);
    for item in fs::read_dir(root)
        .unwrap()
        .flatten()
        .filter(|item| item.file_type().unwrap().is_dir())
    {
        folders(&item.path(), bits);
    }
}

/// Writes a file nobody may change and gives its SHA-256.
fn put(path: &Path, text: &str) -> String {
    let _ = fs::remove_file(path);
    fs::write(path, text).unwrap();
    mode(path, 0o400);
    said(fed(&mut Command::new("sha256sum"), text.as_bytes()))[..64].to_owned()
}

/// An export of three entries of the company cedar for the reader iris, not yet approved.
struct Export {
    home: tempfile::TempDir,
    manifest: Value,
}

impl Drop for Export {
    fn drop(&mut self) {
        folders(self.home.path(), 0o700);
    }
}

impl Export {
    fn new() -> Export {
        let home = tempfile::tempdir().unwrap();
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

    /// Approves the export as it stands, with these fields of the approval changed.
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

/// The files of a view, which are all read-only.
fn contents(root: &Path) -> Vec<(PathBuf, String)> {
    let mut files = vec![];
    for entry in fs::read_dir(root).unwrap().flatten() {
        assert!(entry.metadata().unwrap().permissions().readonly());
        if entry.file_type().unwrap().is_dir() {
            files.extend(contents(&entry.path()));
        } else {
            files.push((entry.path(), fs::read_to_string(entry.path()).unwrap()));
        }
    }
    files.sort();
    files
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
        let mut export = Export::new();
        export.manifest["entries"][0] = with(&export.manifest["entries"][0], change.clone());
        export.seal(json!({}));
        export.refused(&change.to_string());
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
        let mut export = Export::new();
        let file = export.home.path().join(SOURCE).join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let sum = put(&file, text);
        export.manifest["entries"][0] = with(
            &export.manifest["entries"][0],
            json!({"path": path, "sha256": sum}),
        );
        export.seal(json!({}));
        export.refused(path);
    }
    // A file somebody could still change, and one that lies elsewhere.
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
        mode(&root.join(name), open);
        export.refused(name);
        mode(&root.join(name), closed);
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

//! Exercise the operator binary, then open the resulting mount beside real, separate lead seats.
use serde_json::{Value, json};
use std::env;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

const CHANGE: &str = "# Fold the map\nUse the blue crease.\n";
const LEARNED: &str = "# Unfold first\nKeep both sides dry.\n";
const FAILED: &str = "# Tried already\nRed ink ran.\n";
const PRIVATE: &str = "cedarprivate";
const SOURCE: &str = "export/approved/cedar";

fn mode(path: &Path, bits: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(bits)).unwrap();
}

fn dirs(root: &Path, bits: u32) {
    mode(root, bits);
    for item in fs::read_dir(root).unwrap() {
        let item = item.unwrap();
        if item.file_type().unwrap().is_dir() {
            dirs(&item.path(), bits);
        }
    }
}

fn put(path: &Path, text: &str) -> String {
    fs::write(path, text).unwrap();
    mode(path, 0o400);
    let sum = Command::new("sha256sum").arg(path).output().unwrap();
    assert!(sum.status.success());
    String::from_utf8(sum.stdout).unwrap()[..64].to_owned()
}

struct Export {
    home: TempDir,
    manifest: Value,
}

impl Drop for Export {
    fn drop(&mut self) {
        dirs(self.home.path(), 0o700);
    }
}

impl Export {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        let source = root.join(SOURCE);
        fs::create_dir_all(source.join("weekly")).unwrap();
        fs::create_dir(root.join("views")).unwrap();
        mode(&root.join("views"), 0o700);
        fs::write(root.join("cursor"), "unchanged").unwrap();
        put(&source.join("ASK-THE-OWNER.md"), &format!("# {PRIVATE}\n"));
        let manifest = json!({"reader":"iris", "week":"2026-W51", "pair":"east + west", "entries":[
            {"source":"cedar","audience":"iris","kind":"FOR","path":"weekly/FOR.md","at":9,
             "sha256":put(&source.join("weekly/FOR.md"), CHANGE)},
            {"source":"cedar","audience":"all","kind":"LEARNED","path":"LEARNED.md","at":9,
             "sha256":put(&source.join("LEARNED.md"), LEARNED)},
            {"source":"cedar","audience":"all","kind":"FAILED","path":"wall.md","at":2,
             "sha256":put(&source.join("wall.md"), FAILED)}
        ]});
        Self { home, manifest }
    }

    fn seal(&self, changes: Value) {
        let home = self.home.path();
        let digest = put(
            &home.join("export/manifest.json"),
            &self.manifest.to_string(),
        );
        let mut approval = json!({"reader":"iris", "week":"2026-W51", "pair":"east + west",
            "outward_scan_ok":true, "kept_out_ok":true, "manifest_sha256":digest});
        approval
            .as_object_mut()
            .unwrap()
            .extend(changes.as_object().unwrap().clone());
        put(&home.join("approval.json"), &approval.to_string());
        dirs(&home.join("export"), 0o500);
        mode(home, 0o700);
    }

    fn run(&self, name: &str) -> Output {
        let home = self.home.path();
        Command::new(env!("CARGO_BIN_EXE_company_view"))
            .env_clear()
            .env("HOME", home)
            .current_dir(home)
            .arg(home.join("export/manifest.json"))
            .arg(home.join("views").join(name))
            .output()
            .unwrap()
    }

    fn project(&self, name: &str) -> PathBuf {
        let output = self.run(name);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        self.home.path().join("views").join(name)
    }

    fn refused(&self) {
        assert!(!self.run("denied").status.success());
        assert_eq!(
            fs::read_dir(self.home.path().join("views"))
                .unwrap()
                .count(),
            0
        );
    }
}

fn denied_exports() {
    for change in [
        json!({"reader":"fir"}),
        json!({"pair":"old"}),
        json!({"week":"2025-W51"}),
        json!({"outward_scan_ok":false}),
        json!({"kept_out_ok":false}),
        json!({"manifest_sha256":"0".repeat(64)}),
    ] {
        let export = Export::new();
        export.seal(change);
        export.refused();
    }
    let mut export = Export::new();
    export.manifest["week"] = json!("2025-W53");
    export.seal(json!({"week":"2025-W53"}));
    export.refused();
    for (field, value) in [
        ("audience", json!("fir")),
        ("sha256", json!("1".repeat(64))),
        ("kind", json!("ORDER")),
        ("kind", json!({"FOR":null})),
        ("path", json!("weekly//FOR.md")),
        ("path", json!("weekly/../weekly/FOR.md")),
    ] {
        let mut export = Export::new();
        export.manifest["entries"][0][field] = value;
        export.seal(json!({}));
        export.refused();
    }
    for path in [
        "ASK-THE-OWNER.md",
        "cards/PENDING.md",
        "OWNER-THREAD.md",
        "OwnerThread.md",
        "bus/inbox/x.md",
        "outbox/FOR.md",
        "attachments/chart.md",
        "keys/main.md",
        "keystore.md",
        "KeyChain/backup.md",
        "Account.md",
        ".config/x.md",
    ] {
        let mut export = Export::new();
        let source = export.home.path().join(SOURCE);
        let target = source.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::rename(source.join("weekly/FOR.md"), target).unwrap();
        export.manifest["entries"][0]["path"] = json!(path);
        export.seal(json!({}));
        export.refused();
    }
}

fn misplaced_key() {
    let mut export = Export::new();
    let file = export.home.path().join(SOURCE).join("weekly/FOR.md");
    fs::remove_file(&file).unwrap();
    let text = "# Approved title\n-----BEGIN PUBLIC KEY-----\nfixture\n-----END PUBLIC KEY-----\n";
    export.manifest["entries"][0]["sha256"] = json!(put(&file, text));
    export.seal(json!({}));
    export.refused();
}

fn unsafe_files() {
    let export = Export::new();
    export.seal(json!({}));
    let root = export.home.path();
    for (name, bad, good) in [
        ("approval.json", 0o444, 0o400),
        ("export/manifest.json", 0o600, 0o400),
        (SOURCE, 0o700, 0o500),
        ("export/approved/cedar/weekly/FOR.md", 0o600, 0o400),
    ] {
        mode(&root.join(name), bad);
        export.refused();
        mode(&root.join(name), good);
    }
    assert!(!export.run("../views/denied").status.success());
    assert!(!export.run("./denied").status.success());
    let file = root.join(SOURCE).join("weekly/FOR.md");
    fs::hard_link(file, root.join("alias")).unwrap();
    export.refused();

    let export = Export::new();
    let root = export.home.path();
    let weekly = root.join(SOURCE).join("weekly");
    fs::rename(&weekly, root.join("other")).unwrap();
    symlink(root.join("other"), weekly).unwrap();
    mode(&root.join("other"), 0o500);
    export.seal(json!({}));
    export.refused();
}

fn contents(root: &Path) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    assert!(root.metadata().unwrap().permissions().readonly());
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            for (child, text) in contents(&path) {
                files.push((PathBuf::from(entry.file_name()).join(child), text));
            }
        } else {
            assert!(kind.is_file());
            let bits = entry.metadata().unwrap().permissions().mode();
            assert_eq!(bits & 0o333, 0);
            let text = fs::read_to_string(&path).unwrap();
            assert!(!text.contains(PRIVATE));
            files.push((entry.file_name().into(), text));
        }
    }
    files.sort();
    files
}

fn check_index(view: &Path, export: &Export) {
    let index: Value = serde_json::from_slice(&fs::read(view.join("index.json")).unwrap()).unwrap();
    assert_eq!(index["week"], "2026-W51");
    assert_eq!(index["pair"], "east + west");
    let items = index["entries"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["failed_lines"], json!(["Red ink ran."]));
    for (item, (i, title)) in items.iter().zip([
        (2, "Tried already"),
        (1, "Unfold first"),
        (0, "Fold the map"),
    ]) {
        assert_eq!(item["title"], title);
        for key in ["source", "at", "path", "sha256", "kind"] {
            assert_eq!(item[key], export.manifest["entries"][i][key]);
        }
    }
}

// The same local vault machinery as the standing companies. Only the seats' socket and
// each lead's own key cross into its namespace. The operator HOME is never mounted.
const LEADS: &str = r#"
umask 077
. tools/m3/move_company_in.sh
. tools/m2/seat.sh
m1_config
cleanup() {
    set +e
    stop_b
    stop_a
}
trap cleanup EXIT
need_a && need_pack notes && need_pack talk && need_b || exit 1
PA=$M1_PROGRAM
DOOR_A=$T/a.keys/door
PB=$TB/o
DOOR_B=$TB/b.keys/door
FA=$T
SEAT_A=$T/a.seat
SEAT_B=$TB/b.seat
mkdir "$T/cedar" "$T/iris" || exit 2
echo "map ledger: $MARK only in Cedar's room" > "$T/cedar/HANDOVER.md"
echo 'map ledger: irisprivate only here' > "$T/iris/HANDOVER.md"
move_company_in cedar "$T/cedar" >/dev/null || exit 3
move_company_in iris "$T/iris" >/dev/null || exit 4
set -e
field() {
    sed -n "s/^$2=//p" "$T/lead-$1.made"
}
[[ -n $(field iris place) && $(field cedar place) != $(field iris place) ]]
[[ $(field iris person) != $(field cedar person) ]]
lead() {
    local name=$1
    shift
    bwrap --unshare-pid --proc /proc --dev /dev --dir /tmp --dir /work --chdir /work \
        --ro-bind /usr /usr --symlink usr/lib /lib --symlink usr/lib64 /lib64 \
        --ro-bind "$PA" /oneiron --ro-bind "$SEAT_A" /door --bind "$T/lead-$name" /seat \
        --clearenv --setenv HOME /work --setenv PATH /usr/bin \
        --setenv ONEIRON_AS /seat --setenv ONEIRON_DOOR /door \
        --setenv ONEIRON_PLACE "$(field "$name" place)" \
        --setenv ONEIRON_ROOM "$(field "$name" room)" "$@"
}
author=$(lead cedar -- /oneiron hook start --query 'map ledger')
[[ $author == *"$MARK"* ]]
reader=$(lead iris --ro-bind "$VIEW" /view -- /usr/bin/bash -ec '
    grep -Fq "Fold the map" /view/index.json
    grep -Fxq "Use the blue crease." /view/cedar/weekly/FOR.md
    for file in /view/index.json /view/cedar/weekly/FOR.md; do
        if chmod u+w "$file" 2>/dev/null; then
            exit 5
        fi
        if echo changed >> "$file"; then
            exit 6
        fi
    done
    exec /oneiron hook start --query "map ledger"
')
[[ $reader == *irisprivate* && $reader != *"$MARK"* ]]
"#;

fn mounted_opening(view: &Path) {
    let vault = tempfile::tempdir().unwrap();
    let program = env::var_os("M1_PROGRAM")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_BIN_EXE_host-node")).with_file_name("oneiron"));
    let result = Command::new("/bin/bash")
        .args(["-c", LEADS])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", vault.path())
        .env("T", vault.path())
        .env("M1_CONFIG", "/dev/null")
        .env("M1_PROGRAM", program)
        .env("VIEW", view)
        .env("MARK", PRIVATE)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}: {}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn company_exchange_view() {
    let export = Export::new();
    export.seal(json!({}));
    let view = export.project("first");
    check_index(&view, &export);
    let before = contents(&view);
    assert_eq!(before.len(), 4);
    mounted_opening(&view);
    assert!(!export.run("first").status.success());
    assert_eq!(contents(&view), before);
    assert_eq!(contents(&export.project("again")), before);
    let home = export.home.path();
    assert_eq!(
        fs::read_to_string(home.join("cursor")).unwrap(),
        "unchanged"
    );
    assert_eq!(fs::read_dir(home.join("views")).unwrap().count(), 2);
    assert_eq!(fs::read_dir(home).unwrap().count(), 4);

    let mut empty = Export::new();
    empty.manifest["entries"] = json!([]);
    empty.seal(json!({}));
    let files = contents(&empty.project("empty"));
    assert_eq!(files.len(), 1);
    let index: Value = serde_json::from_str(&files[0].1).unwrap();
    assert_eq!(index["entries"], json!([]));
    let empty_root = empty.home.path().join("export");
    mode(&empty_root, 0o700);
    fs::rename(empty_root.join("approved"), empty_root.join("withheld")).unwrap();
    mode(&empty_root, 0o500);
    assert_eq!(contents(&empty.project("no-sources")), files);
    denied_exports();
    misplaced_key();
    unsafe_files();
}

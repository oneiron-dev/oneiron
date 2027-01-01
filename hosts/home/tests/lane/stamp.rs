//! Exercise the public day_stamp entry point against independent hand-ins.
use crate::repo::probe;
use crate::repo::{Repo, run};
use proofs_host::program::{fed, said};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;

const DRIVER: &str = r#"
import importlib.util, json, sys
spec = importlib.util.spec_from_file_location("day_stamp", sys.argv[1])
stamp = importlib.util.module_from_spec(spec)
spec.loader.exec_module(stamp)
json.dump(stamp.prepare(*json.loads(sys.argv[2])), sys.stdout)
"#;

#[track_caller]
pub fn refused(stamp: &Value) {
    assert_eq!(stamp["conflict"], true, "{stamp}");
    assert!(stamp.get("tree").is_none(), "{stamp}");
    assert!(
        stamp["reason"].as_str().is_some_and(|s| !s.is_empty()),
        "{stamp}"
    );
    for (key, empty) in [("generated_diff", json!("")), ("caller_pins", json!({}))] {
        assert!(stamp[key].is_null() || stamp[key] == empty, "{stamp}");
    }
}

fn refs(dir: &Path) -> (String, String, Vec<u8>) {
    let git = |cmd: &[&str]| run(Command::new("git").arg("--git-dir").arg(dir).args(cmd));
    (
        git(&["for-each-ref"]),
        git(&["symbolic-ref", "HEAD"]),
        fs::read(dir.join("HEAD")).unwrap(),
    )
}

impl Repo {
    pub fn new() -> Self {
        let repo = Self::workspace();
        repo.commit();
        repo
    }

    pub fn hand_in(&self, change: impl FnOnce(&Repo)) -> String {
        self.hand_in_on("HEAD", change)
    }

    pub fn hand_in_on(&self, parent: &str, change: impl FnOnce(&Repo)) -> String {
        let base = self.git(&["rev-parse", "HEAD"]);
        self.git(&["reset", "--hard", "-q", parent]);
        change(self);
        self.git(&["add", "-A"]);
        let tree = self.git(&["write-tree"]);
        let commit = self.git(&["commit-tree", &tree, "-p", parent, "-m", "hand-in"]);
        self.git(&["reset", "--hard", "-q", &base]);
        commit
    }

    pub fn prepare(&self, hands: &[&str], intents: Value) -> Value {
        let remote = self.remote.path();
        let caller = || {
            (
                self.git(&["rev-parse", "HEAD"]),
                self.git(&["write-tree"]),
                self.git(&["diff"]),
                refs(&self.path(".git")),
                remote.join("HEAD").exists().then(|| refs(remote)),
            )
        };
        let before = caller();
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lane/day_stamp.py");
        // A shared-core edit can rebuild every pack. Give concurrent tests priority.
        let text = run(probe::command("nice")
            .current_dir(self.local.path())
            .args(["-n", "19", "python3", "-I", "-B", "-c", DRIVER])
            .arg(script)
            .arg(json!([before.0, hands, intents]).to_string()));
        assert_eq!(caller(), before);
        serde_json::from_str(&text).unwrap()
    }

    /// Reconstruct the tree from just the hand-ins and generated patch.
    pub fn replay(&self, hands: &[&str], stamp: &Value) {
        assert!(stamp["tree"].is_string(), "{stamp}");
        let digest = stamp["check_input_digest"].as_str().unwrap();
        assert_eq!(digest.len(), 64);
        assert!(
            digest
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        self.git(&["reset", "--hard", "-q"]);
        for tip in hands {
            self.git(&["cherry-pick", "-n", tip]);
        }
        let patch = stamp["generated_diff"].as_str().unwrap();
        if !patch.is_empty() {
            let apply = &mut Command::new("git");
            apply
                .current_dir(self.local.path())
                .args(["apply", "--index"]);
            said(fed(apply, patch.as_bytes()));
        }
        assert_eq!(stamp["tree"], self.git(&["write-tree"]));
    }
}

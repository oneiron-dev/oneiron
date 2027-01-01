//! Private clone of the workspace that built the test. A source snapshot may have no .git.
#[path = "probe.rs"]
pub mod probe;

#[path = "../../../../packs/declaration_pin.rs"]
mod declaration_pin;
pub use declaration_pin::{holds, line as pin_line};

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

pub struct Repo {
    pub local: TempDir,
    pub remote: TempDir,
}

pub fn run(command: &mut Command) -> String {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{command:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

impl Repo {
    pub fn workspace() -> Self {
        let repo = Self {
            local: tempfile::tempdir().unwrap(),
            remote: tempfile::tempdir().unwrap(),
        };
        run(Command::new("cp")
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args([
                "-R",
                "Cargo.toml",
                "Cargo.lock",
                "rust-toolchain.toml",
                "core",
                "leaves",
                "packs",
                "hosts",
                "proofs",
                "import",
                "workspace-hack",
            ])
            .arg(repo.local.path()));
        repo.git(&["init", "-q", "-b", "shared"]);
        repo.git(&["config", "user.name", "Fixture"]);
        repo.git(&["config", "user.email", "fixture@example.invalid"]);
        repo
    }

    pub fn git(&self, args: &[&str]) -> String {
        run(Command::new("git")
            .current_dir(self.local.path())
            .args(args))
        .trim_end()
        .to_owned()
    }

    pub fn commit(&self) -> String {
        self.git(&["add", "-f", "."]);
        self.git(&["commit", "-qm", "Ordinary work"]);
        self.git(&["rev-parse", "HEAD"])
    }

    pub fn path(&self, file: &str) -> PathBuf {
        self.local.path().join(file)
    }

    pub fn read(&self, file: &str) -> String {
        fs::read_to_string(self.path(file)).unwrap()
    }

    pub fn write(&self, file: &str, text: &str) {
        let path = self.path(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn edit(&self, file: &str, from: &str, to: &str) {
        let text = self.read(file);
        assert_eq!(text.matches(from).count(), 1, "{file}: {from}");
        self.write(file, &text.replace(from, to));
    }
}
